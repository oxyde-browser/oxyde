//! Code compiled ahead of its execution.
//!
//! A source is read several times on its way to its execution: a module first
//! to know what it imports, then to run. Its compiled form is kept here in
//! between, found again by its text, and leaves once it runs. Compiled code
//! holds no reference to a heap: several threads may prepare it while the
//! page goes on.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use crate::bytecode::FunctionProto;
use crate::lexer::SyntaxError;
use crate::module::ModuleInfo;
use crate::value::JsStr;
use crate::{compiler, parser};

/// Total length, in bytes, of the sources whose code is kept; past it, the
/// oldest leave and are compiled again if they ever run.
const MAX_BYTES: usize = 32 * 1024 * 1024;

/// Threads that prepare code at the same time.
const MAX_THREADS: usize = 4;

/// Below this total length, starting threads costs more than it saves.
const WORTH_THREADS: usize = 32 * 1024;

/// From this length on, freeing the tree of a source is left to a thread.
const WORTH_DISCARDING: usize = 256 * 1024;

/// A compiled module.
#[derive(Debug)]
pub(crate) struct ModuleCode {
    /// Creates the top-level functions, as soon as the module is linked.
    pub(crate) functions: Arc<FunctionProto>,
    /// The body.
    pub(crate) body: Arc<FunctionProto>,
    pub(crate) info: Arc<ModuleInfo>,
    /// Top-level bindings: those of `let`, `const` and classes, then of `var`.
    pub(crate) lexical: Vec<JsStr>,
    pub(crate) vars: Vec<JsStr>,
}

type Compiled<T> = Result<Arc<T>, SyntaxError>;
/// Empty while a thread compiles: whoever needs the code then waits for it.
type Slot<T> = Arc<OnceLock<Compiled<T>>>;

struct Store<T> {
    slots: HashMap<Arc<str>, Slot<T>>,
    /// From the oldest to the newest.
    order: VecDeque<Arc<str>>,
    bytes: usize,
}

impl<T> Store<T> {
    fn new() -> Self {
        Self {
            slots: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
        }
    }

    /// The slot of `source`, created if needed.
    fn slot(&mut self, source: &str, limit: usize) -> Slot<T> {
        if let Some(slot) = self.slots.get(source) {
            return Arc::clone(slot);
        }
        let slot = Slot::default();
        if source.len() > limit {
            return slot;
        }
        while self.bytes + source.len() > limit {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.bytes -= oldest.len();
            self.slots.remove(&oldest);
        }
        let key: Arc<str> = Arc::from(source);
        self.bytes += key.len();
        self.order.push_back(Arc::clone(&key));
        self.slots.insert(key, Arc::clone(&slot));
        slot
    }

    fn take(&mut self, source: &str) -> Option<Slot<T>> {
        let (key, slot) = self.slots.remove_entry(source)?;
        self.order.retain(|other| !Arc::ptr_eq(other, &key));
        self.bytes -= key.len();
        Some(slot)
    }
}

fn lock<T>(store: &'static OnceLock<Mutex<Store<T>>>) -> MutexGuard<'static, Store<T>> {
    store
        .get_or_init(|| Mutex::new(Store::new()))
        .lock()
        // Nothing is compiled under the lock.
        .unwrap_or_else(PoisonError::into_inner)
}

static MODULES: OnceLock<Mutex<Store<ModuleCode>>> = OnceLock::new();
static SCRIPTS: OnceLock<Mutex<Store<FunctionProto>>> = OnceLock::new();
/// Scripts of the host, run again in each window.
static SHARED: OnceLock<Mutex<Store<FunctionProto>>> = OnceLock::new();

/// Frees the tree of a source of `length` bytes: that of a long one holds
/// hundreds of thousands of blocks, which another thread gives back while
/// the code runs.
fn discard<T: Send + 'static>(tree: T, length: usize) {
    if length >= WORTH_DISCARDING {
        // Without a thread, the tree is freed here.
        let _ = crate::large_stack_thread().spawn(move || drop(tree));
    }
}

fn compile_module(source: &str) -> Compiled<ModuleCode> {
    let (body, info) = parser::parse_module(source)?;
    let mut lexical = Vec::new();
    compiler::lexical_names(&body, &mut lexical);
    let mut vars = Vec::new();
    compiler::var_names(&body, &mut vars);
    let compiled = compiler::compile_module(&body, info.has_top_level_await);
    discard(body, source.len());
    let (functions, body) = compiled?;
    Ok(Arc::new(ModuleCode {
        functions,
        body,
        info: Arc::new(info),
        lexical,
        vars,
    }))
}

fn compile_script(source: &str) -> Compiled<FunctionProto> {
    let script = parser::parse_program(source)?;
    let code = compiler::compile_script(&script.body, script.strict, false, false, false);
    discard(script, source.len());
    code
}

/// The code of a module, kept until [`take_module`].
pub(crate) fn module(source: &str) -> Compiled<ModuleCode> {
    let slot = lock(&MODULES).slot(source, MAX_BYTES);
    slot.get_or_init(|| compile_module(source)).clone()
}

/// The code of a module about to run; it is kept no longer.
pub(crate) fn take_module(source: &str) -> Compiled<ModuleCode> {
    let slot = lock(&MODULES).take(source).unwrap_or_default();
    slot.get_or_init(|| compile_module(source)).clone()
}

/// The code of a script about to run; it is kept no longer.
pub(crate) fn take_script(source: &str) -> Compiled<FunctionProto> {
    let slot = lock(&SCRIPTS).take(source).unwrap_or_default();
    slot.get_or_init(|| compile_script(source)).clone()
}

/// The code of a script of the host, kept for the next window.
pub(crate) fn shared_script(source: &'static str) -> Compiled<FunctionProto> {
    let slot = lock(&SHARED).slot(source, MAX_BYTES);
    slot.get_or_init(|| compile_script(source)).clone()
}

fn threads_for(count: usize) -> usize {
    std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(MAX_THREADS)
        .min(count)
}

/// Compiles `sources`, each a module, on several threads, and waits for
/// them: [`crate::module_requests`] and the execution of these modules then
/// find their code ready. Errors are reported by those.
pub fn prepare_modules(sources: &[&str]) {
    let missing: Vec<&str> = {
        let store = lock(&MODULES);
        sources
            .iter()
            .copied()
            .filter(|source| !store.slots.contains_key(*source))
            .collect()
    };
    if missing.is_empty() {
        return;
    }
    let long = missing.iter().map(|source| source.len()).sum::<usize>() >= WORTH_THREADS;
    let next = AtomicUsize::new(0);
    let work = || {
        while let Some(source) = missing.get(next.fetch_add(1, Ordering::Relaxed)) {
            let _ = module(source);
        }
    };
    std::thread::scope(|scope| {
        let extra = if long { threads_for(missing.len()) } else { 1 };
        for _ in 1..extra {
            // Without a thread, the others do its share.
            let _ = crate::large_stack_thread().spawn_scoped(scope, work);
        }
        crate::with_large_stack(work);
    });
}

/// Starts to compile `sources`, each a classic script, on other threads, in
/// their order, without waiting. A script that runs before its turn is
/// compiled by who runs it.
pub fn prepare_scripts(sources: &[&str]) {
    let total: usize = sources.iter().map(|source| source.len()).sum();
    if total < WORTH_THREADS {
        return;
    }
    let jobs: Arc<Vec<(Arc<str>, Slot<FunctionProto>)>> = {
        let mut store = lock(&SCRIPTS);
        let jobs = sources.iter().scan(0, |bytes, source| {
            *bytes += source.len();
            // The first to run must not leave for the last.
            (*bytes <= MAX_BYTES).then(|| (Arc::from(*source), store.slot(source, MAX_BYTES)))
        });
        Arc::new(jobs.collect())
    };
    let next = Arc::new(AtomicUsize::new(0));
    // The thread that runs the scripts is busy too.
    for _ in 0..threads_for(jobs.len() + 1).saturating_sub(1) {
        let (jobs, next) = (Arc::clone(&jobs), Arc::clone(&next));
        let _ = crate::large_stack_thread().spawn(move || {
            while let Some((source, slot)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                // Held by this list alone: the script has already run.
                if Arc::strong_count(slot) > 1 {
                    slot.get_or_init(|| compile_script(source));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_store_forgets_the_oldest_first_and_what_is_taken() {
        let mut store = Store::<u8>::new();
        let first = store.slot("aaaa", 10);
        assert!(Arc::ptr_eq(&first, &store.slot("aaaa", 10)));
        store.slot("bbbb", 10);
        store.slot("cccc", 10);
        assert!(store.take("aaaa").is_none());
        assert!(store.take("bbbb").is_some());
        assert!(store.take("bbbb").is_none());
        assert_eq!(
            (store.bytes, store.order.len(), store.slots.len()),
            (4, 1, 1)
        );
        // Too long to be kept: it takes nobody's place.
        store.slot("0123456789a", 10);
        assert_eq!((store.bytes, store.slots.len()), (4, 1));
    }

    #[test]
    fn a_prepared_module_is_compiled_once_then_leaves() {
        let source = "import './prepared-once.js'; export const prepared = 1;";
        prepare_modules(&[source, source]);
        let code = module(source).expect("valid module");
        assert!(Arc::ptr_eq(&code, &module(source).expect("valid module")));
        assert!(Arc::ptr_eq(
            &code,
            &take_module(source).expect("valid module")
        ));
        assert!(!lock(&MODULES).slots.contains_key(source));
    }

    #[test]
    fn prepared_scripts_run_like_the_others() {
        let filler = format!("/*{}*/", "x".repeat(WORTH_THREADS));
        let good = format!("{filler} 6 * 7");
        let bad = format!("{filler} 6 * ;");
        prepare_scripts(&[&good, &bad]);
        let mut vm = crate::Vm::new();
        assert_eq!(vm.eval(&good).expect("valid"), crate::Value::Number(42.0));
        assert!(matches!(vm.eval(&bad), Err(crate::EvalError::Syntax(_))));
        assert!(!lock(&SCRIPTS).slots.contains_key(good.as_str()));
        // Each execution of the same text has its own template objects.
        let tagged = "(x => x)`a`";
        let first = vm.eval(tagged).expect("valid");
        assert!(first != vm.eval(tagged).expect("valid"));
    }
}
