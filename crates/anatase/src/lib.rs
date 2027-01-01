//! Moteur JavaScript de Rutilium, réécriture de V8 en Rust sûr.
//!
//! Même découpage que V8 : analyse ([`lexer`], `parser`), compilation vers un
//! bytecode à registres (`compiler`, à la manière d'Ignition), interprétation
//! (`vm`) et ramasse-miettes traçant (`heap`).
//!
//! ```
//! let mut vm = anatase::Vm::new();
//! let value = vm.eval("[1, 2, 3].map(x => x * 2).join('-')").expect("script valide");
//! assert_eq!(vm.display(&value), "2-4-6");
//! ```
//!
//! ÉTAT : interpréteur seul (pas de compilation à la volée), ramasse-miettes
//! non générationnel. Ce qui manque au langage est listé en tête de
//! `parser`, `compiler` et `builtins`, et dans `conformance/README.md`.

// Les conversions portent le nom des opérations abstraites d'ECMA-262
// (ToNumber, ToString, ToObject…) et ont besoin de la machine en écriture.
#![allow(clippy::wrong_self_convention, reason = "noms repris d'ECMA-262")]

mod ast;
pub mod bigint;
mod builtins;
mod bytecode;
mod compiler;
mod heap;
mod internal;
pub mod lexer;
mod module;
mod names;
mod object;
mod ops;
mod parser;
mod prepared;
mod regexp;
pub mod value;
mod vm;

pub use builtins::{ConsoleMessage, SharedStorage, system_ms};
pub use lexer::SyntaxError;
pub use module::{ImportPreparer, ModuleLoader, module_requests};
pub use prepared::{prepare_modules, prepare_scripts};
pub use value::{JsStr, ObjId, PropertyKey, Symbol, Value};
pub use vm::{
    HostHooks, HostKey, JsResult, NativeDataFn, NativeFn, Vm, WeakObject, set_error_tracing,
};

/// Échec de l'évaluation d'un script.
#[derive(Clone, Debug, PartialEq)]
pub enum EvalError {
    /// Le source n'est pas un script valide (ou utilise une syntaxe non prise en charge).
    Syntax(SyntaxError),
    /// Le script a levé une exception non rattrapée.
    Thrown {
        /// Valeur levée.
        value: Value,
        /// Sa représentation (« TypeError: … »).
        message: String,
    },
}

impl std::fmt::Display for EvalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Syntax(e) => write!(f, "SyntaxError: {e}"),
            Self::Thrown { message, .. } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for EvalError {}

impl Vm {
    /// Compile et exécute `source` comme un script ; renvoie la valeur de sa
    /// dernière instruction-expression de premier niveau.
    ///
    /// L'analyse et l'exécution sont récursives : à appeler depuis un fil
    /// disposant d'une pile confortable, voir [`with_large_stack`].
    ///
    /// # Errors
    /// [`EvalError::Syntax`] si le source est invalide, [`EvalError::Thrown`]
    /// si le script lève une exception non rattrapée.
    pub fn eval(&mut self, source: &str) -> Result<Value, EvalError> {
        let proto = prepared::take_script(source).map_err(EvalError::Syntax)?;
        let result = self.run_script(proto);
        // Fin de la tâche : les réactions de promesses en attente s'exécutent.
        self.run_microtasks();
        result.map_err(|value| {
            let message = self.display(&value);
            EvalError::Thrown { value, message }
        })
    }

    /// Compile et exécute `source` comme un script global depuis du code en
    /// cours d'exécution (`eval`, `Function`). Une erreur de syntaxe devient
    /// une exception `SyntaxError`.
    pub(crate) fn eval_global(&mut self, source: &str) -> JsResult {
        let proto = parser::parse_eval(source, false)
            .and_then(|script| {
                compiler::compile_script(&script.body, script.strict, false, false, true)
            })
            .map_err(|error| self.error("SyntaxError", &error.message))?;
        self.run_script(proto)
    }

    /// Compile et exécute `source` comme un script distinct, depuis du code
    /// en cours d'exécution (une fonction de l'hôte qui évalue un script).
    ///
    /// # Errors
    /// `SyntaxError` si le source est invalide ; toute valeur levée par le script.
    pub fn eval_script(&mut self, source: &str) -> vm::JsResult {
        let proto = parser::parse_program(source)
            .and_then(|script| {
                compiler::compile_script(&script.body, script.strict, false, false, false)
            })
            .map_err(|error| self.error("SyntaxError", &error.message))?;
        self.run_script(proto)
    }

    /// Like [`Vm::eval_script`], for a script of the host: its code is
    /// compiled once for all the windows that run it.
    ///
    /// # Errors
    /// `SyntaxError` if the source is invalid; any value the script throws.
    pub fn eval_shared_script(&mut self, source: &'static str) -> vm::JsResult {
        let proto = prepared::shared_script(source)
            .map_err(|error| self.error("SyntaxError", &error.message))?;
        self.run_script(proto)
    }

    /// Messages écrits par `console.*` depuis le dernier appel, dans l'ordre.
    pub fn take_console(&mut self) -> Vec<ConsoleMessage> {
        std::mem::take(&mut self.console)
    }
}

/// Taille de la pile du fil d'exécution des scripts (64 Mio, réservés mais
/// engagés seulement à l'usage).
const SCRIPT_STACK_BYTES: usize = 64 * 1024 * 1024;

/// Stack that nested native calls may use on a thread started by
/// [`with_large_stack`]; what remains is left to the deepest call itself.
const NATIVE_STACK_BUDGET: usize = SCRIPT_STACK_BYTES - 16 * 1024 * 1024;

thread_local! {
    /// Address near the bottom of the stack of a thread started by
    /// [`with_large_stack`]; `None` on any other thread.
    static STACK_BASE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Whether the current thread, started by [`with_large_stack`], still has
/// stack for one more nested native call; `None` on any other thread, whose
/// stack size is unknown.
pub(crate) fn native_stack_left() -> Option<bool> {
    let base = STACK_BASE.with(std::cell::Cell::get)?;
    let marker = 0u8;
    let here = std::ptr::from_ref(&marker).addr();
    // The stack grows downwards on every supported target.
    Some(base.saturating_sub(here) < NATIVE_STACK_BUDGET)
}

fn large_stack_thread() -> std::thread::Builder {
    std::thread::Builder::new()
        .name("anatase".to_owned())
        .stack_size(SCRIPT_STACK_BYTES)
}

/// Exécute `work` sur un fil dédié doté d'une grande pile, et attend son résultat.
///
/// L'analyseur, le compilateur et les appels natifs → JavaScript sont
/// récursifs ; leurs profondeurs sont bornées, mais ces bornes supposent
/// davantage de pile que le fil principal d'une application Windows (1 Mio).
///
/// # Panics
/// Propage une panique survenue dans `work`.
pub fn with_large_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let work = || {
        // The stack of this thread starts about here: remember it, so that
        // nested native calls are bounded by the stack they really use.
        let marker = 0u8;
        STACK_BASE.with(|base| base.set(Some(std::ptr::from_ref(&marker).addr())));
        work()
    };
    std::thread::scope(|scope| {
        let spawned = large_stack_thread().spawn_scoped(scope, work);
        match spawned {
            Ok(handle) => match handle.join() {
                Ok(value) => value,
                Err(panic) => std::panic::resume_unwind(panic),
            },
            // Impossible de créer le fil (ressources épuisées) : on ne peut
            // rien exécuter sans risquer de déborder la pile courante.
            Err(error) => {
                std::panic::panic_any(format!("cannot create the JavaScript thread: {error}"))
            }
        }
    })
}

#[cfg(test)]
mod tests;
