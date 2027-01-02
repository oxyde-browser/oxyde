//! Modules ECMAScript : chargement, liaison et évaluation.
//!
//! Chaque module possède une portée, un objet dont le prototype est l'objet
//! global : ses déclarations de premier niveau en sont les propriétés. Une
//! liaison importée est un accesseur qui lit la propriété correspondante dans
//! la portée du module exportateur ; elle reste donc « vivante », comme
//! l'exige le langage.
//!
//! L'hôte fournit le texte des modules par un [`ModuleLoader`].
//!
//! `import()` charge le module dans une microtâche : la promesse rendue
//! n'est jamais réglée pendant l'appel.
//!
//! L'évaluation suit les modules cycliques de la norme (ECMA-262
//! §16.2.1.5.3) : un module qui emploie `await` au premier niveau rend la
//! main, ses frères s'exécutent, et ceux qui l'importent attendent sa fin.

use std::sync::Arc;

use crate::bytecode::FunctionProto;
use crate::heap::{Kind, Object, PromiseState, Property, Slot};
use crate::lexer::SyntaxError;
use crate::value::{JsStr, ObjId, PropertyKey, Value};
use crate::vm::{JsResult, Vm};
use crate::{EvalError, parser, prepared};

/// Fournit un module à la machine : reçoit le spécificateur écrit dans
/// `import … from "spécificateur"` et l'identifiant du module qui l'importe ;
/// rend l'identifiant du module importé (son adresse résolue) et son texte.
pub type ModuleLoader = fn(&mut Vm, &str, &str) -> Result<(String, String), String>;

/// Préparation, par l'hôte, d'un `import()` dont le module n'est pas encore
/// disponible : reçoit le spécificateur, le référent et une fonction `prêt`.
/// S'il rend `true`, l'import attend ; l'hôte appellera `prêt()` une fois le
/// module (et ce qu'il importe) fourni au chargeur, ou `prêt(message)` pour
/// le faire échouer. S'il rend `false`, l'import se poursuit aussitôt.
///
/// L'hôte doit garder `prêt` en vie (racine du ramasse-miettes) tant qu'il
/// ne l'a pas appelée.
pub type ImportPreparer = fn(&mut Vm, &str, &str, &Value) -> bool;

/// Fonction `prêt` d'un import en attente : `data` porte la promesse, le
/// spécificateur, le référent et la nature de l'import.
fn import_ready(vm: &mut Vm, data: &[Value], _this: &Value, args: &[Value]) -> JsResult {
    let (Some(promise), Some(Value::String(specifier)), Some(Value::String(referrer))) = (
        data.first().and_then(Value::as_object),
        data.get(1),
        data.get(2),
    ) else {
        return Ok(Value::Undefined);
    };
    let source = match data.get(3) {
        Some(Value::Number(kind)) if *kind == 1.0 => 1,
        Some(Value::Number(kind)) if *kind == 2.0 => 2,
        _ => 0,
    };
    match args.first() {
        Some(Value::String(message)) => {
            let thrown = vm.type_error(&format!("module '{specifier}' not found: {message}"));
            vm.settle(promise, true, thrown);
        }
        _ => {
            let (specifier, referrer) = (JsStr::clone(specifier), JsStr::clone(referrer));
            vm.run_import_now(promise, &specifier, &referrer, source);
        }
    }
    Ok(Value::Undefined)
}

/// Nombre maximal de modules chargés dans une machine.
const MAX_MODULES: usize = 10_000;
/// Profondeur maximale d'une chaîne d'importations.
const MAX_DEPTH: usize = 400;

/// Sépare, dans une demande de module, le spécificateur de son type.
const TYPE_MARK: char = '\u{1}';

/// Demande du module `specifier` avec l'attribut `type: kind`.
pub(crate) fn typed_request(specifier: &str, kind: &str) -> String {
    format!("{specifier}{TYPE_MARK}{kind}")
}

/// Spécificateur et type (attribut `type`) d'une demande de module.
fn split_request(request: &str) -> (&str, Option<&str>) {
    match request.split_once(TYPE_MARK) {
        Some((specifier, kind)) => (specifier, Some(kind)),
        None => (request, None),
    }
}

/// Liaison importée par un module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Import {
    /// Index du module source dans [`ModuleInfo::requests`].
    pub(crate) request: usize,
    /// Nom exporté par la source ; `None` : l'espace de noms entier (`* as`).
    pub(crate) name: Option<JsStr>,
    pub(crate) local: JsStr,
    /// 0 : importation ordinaire ; 1 : `import source` ; 2 : `import defer`.
    pub(crate) phase: u8,
}

/// Ce qu'un module importe et exporte, relevé à l'analyse.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ModuleInfo {
    /// Spécificateurs des modules demandés, sans doublon, dans l'ordre du texte.
    pub(crate) requests: Vec<JsStr>,
    /// Pour chaque demande, le nombre de fois où elle est faite, et parmi
    /// elles le nombre d'`import defer`.
    pub(crate) uses: Vec<u32>,
    pub(crate) deferred: Vec<u32>,
    /// Nombre de demandes lues, et pour chaque module demandé le rang de sa
    /// première demande et celui de la première qui n'est pas `import defer`.
    sequence: u32,
    first_use: Vec<u32>,
    eager_use: Vec<Option<u32>>,
    pub(crate) imports: Vec<Import>,
    /// (nom exporté, liaison locale).
    pub(crate) local_exports: Vec<(JsStr, JsStr)>,
    /// (nom exporté, module source, nom dans la source ; `None` : espace de noms).
    pub(crate) indirect_exports: Vec<(JsStr, usize, Option<JsStr>)>,
    /// Modules réexportés en bloc (`export * from`).
    pub(crate) star_exports: Vec<usize>,
    /// Le module emploie `await` au premier niveau : son corps s'exécute
    /// comme une fonction async.
    pub(crate) has_top_level_await: bool,
}

impl ModuleInfo {
    /// Index de `specifier` dans les modules demandés, ajouté au besoin.
    pub(crate) fn request(&mut self, specifier: &str) -> usize {
        self.sequence += 1;
        if let Some(index) = self.requests.iter().position(|r| &**r == specifier) {
            if let Some(count) = self.uses.get_mut(index) {
                *count += 1;
            }
            if let Some(eager @ None) = self.eager_use.get_mut(index) {
                *eager = Some(self.sequence);
            }
            return index;
        }
        self.requests.push(JsStr::from(specifier));
        self.uses.push(1);
        self.deferred.push(0);
        self.first_use.push(self.sequence);
        self.eager_use.push(Some(self.sequence));
        self.requests.len() - 1
    }

    /// La dernière demande lue, celle du module `index`, était un
    /// `import defer`.
    pub(crate) fn mark_deferred(&mut self, index: usize) {
        if let Some(count) = self.deferred.get_mut(index) {
            *count += 1;
        }
        if let Some(eager) = self.eager_use.get_mut(index)
            && *eager == Some(self.sequence)
        {
            *eager = None;
        }
    }

    /// Modules demandés dans l'ordre où ils s'évaluent : un module importé
    /// à la fois par `import defer` et par un import ordinaire l'est à la
    /// place du second.
    fn evaluation_order(&self) -> Vec<usize> {
        let rank = |index: usize| {
            self.eager_use
                .get(index)
                .copied()
                .flatten()
                .or_else(|| self.first_use.get(index).copied())
                .unwrap_or(0)
        };
        let mut order: Vec<usize> = (0..self.requests.len()).collect();
        order.sort_by_key(|index| rank(*index));
        order
    }

    /// Vrai si la demande `index` n'est faite que par des `import defer` :
    /// le module n'est alors évalué qu'à son premier usage.
    pub(crate) fn defer_only(&self, index: usize) -> bool {
        let deferred = self.deferred.get(index).copied().unwrap_or(0);
        deferred > 0 && self.uses.get(index).copied() == Some(deferred)
    }

    /// Vrai si `name` est déjà exporté par ce module.
    pub(crate) fn exports(&self, name: &str) -> bool {
        self.local_exports.iter().any(|(n, _)| &**n == name)
            || self.indirect_exports.iter().any(|(n, _, _)| &**n == name)
    }
}

#[derive(Clone, Debug)]
enum ModuleState {
    Loaded,
    Linked,
    Evaluating,
    /// Évalué, mais lui ou une de ses dépendances attend encore (`await`
    /// de premier niveau).
    EvaluatingAsync,
    Evaluated,
    Failed(Value),
}

/// Place d'un module dans l'évaluation asynchrone (`[[AsyncEvaluationOrder]]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AsyncRank {
    /// Le module s'évalue de façon synchrone.
    Unset,
    /// Il attend, ou ses dépendances attendent : rang dans l'ordre de départ.
    Rank(u64),
    /// Son évaluation asynchrone est finie.
    Done,
}

/// Module chargé dans une machine.
#[derive(Debug)]
pub(crate) struct ModuleRecord {
    scope: ObjId,
    info: Arc<ModuleInfo>,
    /// Création des fonctions de premier niveau ; consommée par la liaison.
    functions: Option<Arc<FunctionProto>>,
    /// Code du module ; consommé par son évaluation.
    proto: Option<Arc<FunctionProto>>,
    /// Identifiants des modules demandés, dans l'ordre de `info.requests`.
    deps: Vec<JsStr>,
    state: ModuleState,
    namespace: Option<ObjId>,
    /// Espace de noms différé (`import defer`), distinct de l'ordinaire.
    deferred_namespace: Option<ObjId>,
    /// Parcours en profondeur de l'évaluation : rang de visite, et plus
    /// petit rang atteint (détection des cycles).
    dfs_index: usize,
    dfs_ancestor: usize,
    /// Premier module visité du cycle auquel celui-ci appartient.
    cycle_root: Option<JsStr>,
    async_rank: AsyncRank,
    /// Promesse de la fin de l'évaluation, si elle a été demandée pour ce
    /// module (`[[TopLevelCapability]]`).
    capability: Option<ObjId>,
    /// Modules qui attendent la fin de celui-ci.
    async_parents: Vec<JsStr>,
    /// Nombre de dépendances dont ce module attend la fin.
    pending_async: usize,
}

impl ModuleRecord {
    /// Ajoute à `out` les valeurs que le module garde en vie.
    pub(crate) fn trace(&self, out: &mut Vec<Value>) {
        out.push(Value::Object(self.scope));
        out.extend(self.namespace.map(Value::Object));
        out.extend(self.deferred_namespace.map(Value::Object));
        out.extend(self.capability.map(Value::Object));
        if let ModuleState::Failed(value) = &self.state {
            out.push(value.clone());
        }
    }
}

/// Spécificateurs des modules qu'importe statiquement `source`, dans l'ordre
/// du texte et sans doublon. Sert à l'hôte pour précharger un graphe de modules.
///
/// # Errors
/// L'erreur de syntaxe de `source`.
pub fn module_requests(source: &str) -> Result<Vec<String>, SyntaxError> {
    let code = prepared::module(source)?;
    // Sans doublon : un même fichier peut être demandé sous deux types.
    let mut requests: Vec<String> = Vec::new();
    for request in &code.info.requests {
        let specifier = split_request(request).0.to_owned();
        if !requests.contains(&specifier) {
            requests.push(specifier);
        }
    }
    Ok(requests)
}

/// Identifiant de module porté par une fonction native (`data[at]`).
fn module_id(data: &[Value], at: usize) -> Option<JsStr> {
    match data.get(at) {
        Some(Value::String(id)) => Some(JsStr::clone(id)),
        _ => None,
    }
}

/// Le corps du module `data[0]`, qui attendait, s'est terminé.
fn module_body_fulfilled(vm: &mut Vm, data: &[Value], _this: &Value, _args: &[Value]) -> JsResult {
    if let Some(id) = module_id(data, 0) {
        vm.async_module_fulfilled(&id);
    }
    Ok(Value::Undefined)
}

/// Le corps du module `data[0]`, qui attendait, a levé `args[0]`.
fn module_body_rejected(vm: &mut Vm, data: &[Value], _this: &Value, args: &[Value]) -> JsResult {
    if let Some(id) = module_id(data, 0) {
        let thrown = args.first().cloned().unwrap_or(Value::Undefined);
        vm.async_module_rejected(&id, &thrown);
    }
    Ok(Value::Undefined)
}

/// Le module `data[1]` est évalué : son espace de noms tient la promesse
/// d'`import()` `data[0]`.
fn import_fulfilled(vm: &mut Vm, data: &[Value], _this: &Value, _args: &[Value]) -> JsResult {
    let (Some(promise), Some(id)) = (data.first().and_then(Value::as_object), module_id(data, 1))
    else {
        return Ok(Value::Undefined);
    };
    let deferred = data.get(2) == Some(&Value::Bool(true));
    match vm.module_namespace_of(&id, deferred) {
        Ok(namespace) => vm.resolve_promise(promise, Value::Object(namespace)),
        Err(thrown) => vm.settle(promise, true, thrown),
    }
    Ok(Value::Undefined)
}

/// L'évaluation a échoué : la promesse d'`import()` `data[0]` est rejetée.
fn import_rejected(vm: &mut Vm, data: &[Value], _this: &Value, args: &[Value]) -> JsResult {
    if let Some(promise) = data.first().and_then(Value::as_object) {
        let thrown = args.first().cloned().unwrap_or(Value::Undefined);
        vm.settle(promise, true, thrown);
    }
    Ok(Value::Undefined)
}

/// `import.defer()` : attend l'une après l'autre les promesses du tableau
/// `data[3]`, puis tient `data[0]` avec l'espace de noms différé de `data[1]`.
fn import_defer_step(vm: &mut Vm, data: &[Value], this: &Value, args: &[Value]) -> JsResult {
    let (Some(promise), Some(waiting)) = (data.first().and_then(Value::as_object), data.get(3))
    else {
        return Ok(Value::Undefined);
    };
    let pop = vm.get(waiting, "pop")?;
    match vm.call(&pop, waiting, &[])? {
        Value::Object(next) => {
            let step = vm.new_native_data(import_defer_step, data.to_vec());
            let failed = vm.new_native_data(import_rejected, vec![Value::Object(promise)]);
            vm.promise_then(next, step, failed, None);
            Ok(Value::Undefined)
        }
        _ => import_fulfilled(vm, data, this, args),
    }
}

/// Ce que désigne un nom exporté (`ResolveExport`, ECMA-262 §16.2.1.7.3.2).
enum Resolved {
    /// Liaison : portée du module qui la déclare et nom local.
    Binding(ObjId, JsStr),
    /// Aucun export de ce nom.
    Missing,
    /// Deux `export *` fournissent ce nom avec des liaisons différentes.
    Ambiguous,
}

/// Accesseur d'une liaison importée : lit `data[1]` dans la portée `data[0]`.
fn import_getter(vm: &mut Vm, data: &[Value], _this: &Value, _args: &[Value]) -> JsResult {
    let (Some(scope), Some(Value::String(name))) =
        (data.first().and_then(Value::as_object), data.get(1))
    else {
        return Ok(Value::Undefined);
    };
    let dead = matches!(
        vm.heap.get(scope).props.get(name).map(|p| &p.slot),
        None | Some(Slot::Data(Value::Hole))
    );
    if dead {
        return Err(vm.error(
            "ReferenceError",
            &format!("{name} is used before its initialization"),
        ));
    }
    vm.get(&Value::Object(scope), name)
}

impl Vm {
    /// Fixe l'identifiant des scripts classiques : c'est le référent passé au
    /// chargeur de modules pour leurs `import()`.
    pub fn set_script_url(&mut self, url: &str) {
        self.script_url = JsStr::from(url);
    }

    /// `import(specifier)` depuis du code dont la portée de module est
    /// `scope` (`None` : script classique). Rend la promesse de l'espace de
    /// noms ; le chargement se fait dans une microtâche.
    pub(crate) fn dynamic_import(
        &mut self,
        specifier: &Value,
        scope: Option<ObjId>,
        source: u8,
        options: &Value,
    ) -> Value {
        let promise = self.new_promise();
        let meta = scope.and_then(|scope| {
            match self
                .heap
                .get(scope)
                .props
                .get("import.meta")
                .map(|p| &p.slot)
            {
                Some(Slot::Data(meta)) => Some(meta.clone()),
                _ => None,
            }
        });
        let url = match meta {
            Some(meta) => self.get(&meta, "url").ok(),
            None => None,
        };
        let referrer = match url {
            Some(Value::String(url)) => url,
            _ => JsStr::clone(&self.script_url),
        };
        let request = self.to_string(specifier).and_then(|specifier| {
            Ok(match self.import_type(options)? {
                Some(kind) => JsStr::from(typed_request(&specifier, &kind)),
                None => specifier,
            })
        });
        match request {
            Ok(specifier) => self.jobs.push_back(crate::builtins::promise::Job::Import {
                promise,
                specifier,
                referrer,
                source,
                realm: self.realm(),
            }),
            Err(thrown) => self.settle(promise, true, thrown),
        }
        Value::Object(promise)
    }

    /// Attribut `type` du second argument d'`import()` : `{ with: { type } }`.
    /// Tout y est vérifié : les options et `with` sont des objets, les
    /// valeurs des chaînes, et `type` est le seul attribut reconnu.
    fn import_type(&mut self, options: &Value) -> JsResult<Option<JsStr>> {
        if *options == Value::Undefined {
            return Ok(None);
        }
        if options.as_object().is_none() {
            return Err(self.type_error("import(): the options must be an object"));
        }
        let attributes = self.get(options, "with")?;
        if attributes == Value::Undefined {
            return Ok(None);
        }
        let Some(id) = attributes.as_object() else {
            return Err(self.type_error("import(): 'with' must be an object"));
        };
        let mut kind = None;
        let mut unsupported = None;
        for key in self.enumerable_own_keys(id)? {
            let Value::String(value) = self.get(&attributes, &key)? else {
                return Err(
                    self.type_error("import(): the value of an import attribute must be a string")
                );
            };
            if &*key == "type" {
                kind = Some(value);
            } else {
                unsupported.get_or_insert(key);
            }
        }
        if let Some(key) = unsupported {
            return Err(self.type_error(&format!(
                "import(): import attribute '{key}' is not supported"
            )));
        }
        Ok(kind)
    }

    /// Microtâche d'un `import()` : règle `promise` avec l'espace de noms du
    /// module, ou la rejette avec l'erreur de chargement ou d'évaluation.
    ///
    /// `source` : `import.source(…)`. Le module est chargé, puis la promesse
    /// est rejetée : un module écrit en JavaScript n'a pas de source à
    /// rendre (ECMA-262, `GetModuleSource`).
    pub(crate) fn run_import(
        &mut self,
        promise: ObjId,
        specifier: &JsStr,
        referrer: &JsStr,
        source: u8,
    ) {
        // L'hôte peut avoir à aller chercher le module : l'import attend.
        if let Some(prepare) = self.import_preparer {
            let ready = self.new_native_data(
                import_ready,
                vec![
                    Value::Object(promise),
                    Value::String(JsStr::clone(specifier)),
                    Value::String(JsStr::clone(referrer)),
                    Value::Number(f64::from(source)),
                ],
            );
            let (bare, _) = split_request(specifier);
            let bare = bare.to_owned();
            if prepare(self, &bare, referrer, &ready) {
                return;
            }
        }
        self.run_import_now(promise, specifier, referrer, source);
    }

    /// Suite de [`Vm::run_import`], une fois le module disponible.
    fn run_import_now(&mut self, promise: ObjId, specifier: &JsStr, referrer: &JsStr, source: u8) {
        if source == 1 {
            let thrown = match self.load_only(specifier, referrer) {
                Ok(()) => self.error(
                    "SyntaxError",
                    "import.source: this module has no source to provide",
                ),
                Err(thrown) => thrown,
            };
            self.settle(promise, true, thrown);
            return;
        }
        // Un chargement ou une liaison qui échoue ne laisse aucun module à
        // moitié chargé : les importations suivantes repartent d'un état sain.
        let before = self.modules.len();
        let loaded = self
            .load_request(specifier, referrer, 0)
            .and_then(|id| self.link_modules().map(|()| id));
        let id = match loaded {
            Ok(id) => id,
            Err(thrown) => {
                self.modules.truncate(before);
                self.settle(promise, true, thrown);
                return;
            }
        };
        let failed = self.new_native_data(import_rejected, vec![Value::Object(promise)]);
        if source == 2 {
            // `import.defer(…)` : chargé et lié, évalué au premier usage ;
            // seuls partent tout de suite les modules du graphe qui
            // emploient `await` au premier niveau, et l'import les attend.
            let mut asynchronous = Vec::new();
            self.async_dependencies(&id, &mut Vec::new(), &mut asynchronous);
            let mut waiting: Vec<Value> = asynchronous
                .iter()
                .map(|dep| Value::Object(self.evaluate_module(dep)))
                .collect();
            waiting.reverse();
            let waiting = self.new_array(waiting);
            let step = self.new_native_data(
                import_defer_step,
                vec![
                    Value::Object(promise),
                    Value::String(id),
                    Value::Bool(true),
                    waiting,
                ],
            );
            let started = self.promise_resolve(&Value::Undefined);
            self.promise_then(started, step, failed, None);
            return;
        }
        let evaluated = self.evaluate_module(&id);
        let done = self.new_native_data(
            import_fulfilled,
            vec![Value::Object(promise), Value::String(id)],
        );
        self.promise_then(evaluated, done, failed, None);
    }

    /// Charge le module que désigne `request` (un spécificateur, suivi le cas
    /// échéant de son type) depuis `referrer`, et rend sa clé. Avec le type
    /// `json` ou `text`, le module est synthétique : son seul export,
    /// `default`, est la valeur du fichier.
    fn load_request(&mut self, request: &str, referrer: &str, depth: usize) -> JsResult<JsStr> {
        let (specifier, kind) = split_request(request);
        let Some(loader) = self.module_loader else {
            return Err(
                self.type_error(&format!("module '{specifier}' not found: no module loader"))
            );
        };
        let (id, source) = match loader(self, specifier, referrer) {
            Ok(loaded) => loaded,
            Err(message) => {
                return Err(self.type_error(&format!("module '{specifier}' not found: {message}")));
            }
        };
        let Some(kind) = kind else {
            let id: JsStr = JsStr::from(id);
            self.load_module(&id, &source, depth)?;
            return Ok(id);
        };
        let key: JsStr = JsStr::from(typed_request(&id, kind));
        if self.modules.contains_key(&key) {
            return Ok(key);
        }
        if self.modules.len() >= MAX_MODULES {
            return Err(self.error("RangeError", "too many nested or loaded modules"));
        }
        let value = match kind {
            "json" => self.parse_json_text(&source)?,
            "text" => Value::string(&source),
            other => {
                return Err(self.type_error(&format!(
                    "module '{specifier}': type '{other}' is not supported"
                )));
            }
        };
        let scope = self.heap.alloc(Object::new(None, Kind::Ordinary));
        self.define_hidden(scope, parser::DEFAULT_EXPORT, value);
        let info = ModuleInfo {
            local_exports: vec![(JsStr::from("default"), JsStr::from(parser::DEFAULT_EXPORT))],
            ..ModuleInfo::default()
        };
        self.modules.insert(
            JsStr::clone(&key),
            ModuleRecord {
                scope,
                info: Arc::new(info),
                functions: None,
                proto: None,
                deps: Vec::new(),
                state: ModuleState::Loaded,
                namespace: None,
                deferred_namespace: None,
                dfs_index: 0,
                dfs_ancestor: 0,
                cycle_root: None,
                async_rank: AsyncRank::Unset,
                capability: None,
                async_parents: Vec::new(),
                pending_async: 0,
            },
        );
        Ok(key)
    }

    /// Charge et lie le module `specifier`, sans l'évaluer.
    fn load_only(&mut self, specifier: &JsStr, referrer: &JsStr) -> JsResult<()> {
        let before = self.modules.len();
        let loaded = self
            .load_request(specifier, referrer, 0)
            .and_then(|_| self.link_modules());
        if loaded.is_err() {
            self.modules.truncate(before);
        }
        loaded
    }

    pub(crate) fn import_namespace(
        &mut self,
        specifier: &JsStr,
        referrer: &JsStr,
    ) -> JsResult<ObjId> {
        // Un chargement ou une liaison qui échoue ne laisse aucun module à
        // moitié chargé : les importations suivantes repartent d'un état sain.
        let before = self.modules.len();
        let loaded = self.load_request(specifier, referrer, 0);
        let id = match loaded.and_then(|id| self.link_modules().map(|()| id)) {
            Ok(id) => id,
            Err(thrown) => {
                self.modules.truncate(before);
                return Err(thrown);
            }
        };
        self.evaluate_module_sync(&id)?;
        self.module_namespace(&id)
    }

    /// Évalue le module `id` et rend ce qu'il a levé. Pour les appelants
    /// qui ne savent pas attendre (espace de noms différé, `ShadowRealm`) :
    /// un module qui attend encore est tenu pour évalué.
    fn evaluate_module_sync(&mut self, id: &JsStr) -> JsResult<()> {
        let promise = self.evaluate_module(id);
        self.module_outcome(promise).unwrap_or(Ok(()))
    }

    /// Sort de la promesse d'évaluation `promise` : `None` si elle attend
    /// encore. Un rejet lu ici est tenu pour traité.
    fn module_outcome(&mut self, promise: ObjId) -> Option<JsResult<()>> {
        let Kind::Promise(data) = &mut self.heap.get_mut(promise).kind else {
            return Some(Ok(()));
        };
        match &data.state {
            PromiseState::Pending => None,
            PromiseState::Fulfilled(_) => Some(Ok(())),
            PromiseState::Rejected(reason) => {
                let reason = reason.clone();
                data.handled = true;
                Some(Err(reason))
            }
        }
    }

    /// Installe la fonction qui prépare les `import()` (voir
    /// [`ImportPreparer`]).
    pub fn set_import_preparer(&mut self, preparer: ImportPreparer) {
        self.import_preparer = Some(preparer);
    }

    /// `import(specifier)` lancé par l'hôte, depuis le référent `referrer` :
    /// rend la promesse de l'espace de noms du module.
    pub fn import_module(&mut self, specifier: &str, referrer: &str) -> Value {
        let promise = self.new_promise();
        self.jobs.push_back(crate::builtins::promise::Job::Import {
            promise,
            specifier: JsStr::from(specifier),
            referrer: JsStr::from(referrer),
            source: 0,
            realm: self.realm(),
        });
        Value::Object(promise)
    }

    /// Installe la fonction qui fournit le texte des modules importés.
    pub fn set_module_loader(&mut self, loader: ModuleLoader) {
        self.module_loader = Some(loader);
    }

    /// Charge `source` comme le module d'identifiant `id`, avec tous les
    /// modules qu'il importe, puis les évalue dans l'ordre de leurs
    /// dépendances. Un module déjà évalué ne l'est pas une seconde fois.
    ///
    /// # Errors
    /// [`EvalError::Syntax`] si `source` est invalide, [`EvalError::Thrown`]
    /// pour toute autre erreur (module introuvable, export manquant,
    /// exception levée par un module).
    pub fn eval_module(&mut self, source: &str, id: &str) -> Result<(), EvalError> {
        let id: JsStr = JsStr::from(id);
        if !self.modules.contains_key(&id)
            && let Err(error) = prepared::module(source)
        {
            self.run_microtasks();
            return Err(EvalError::Syntax(error));
        }
        let started = self
            .load_module(&id, source, 0)
            .and_then(|()| self.link_modules())
            .map(|()| self.evaluate_module(&id));
        // Ce que le module a levé sans attendre est connu tout de suite.
        let mut outcome = match started {
            Ok(promise) => self.module_outcome(promise).ok_or(promise),
            Err(thrown) => Ok(Err(thrown)),
        };
        // Fin de la tâche : les réactions de promesses en attente s'exécutent.
        self.run_microtasks();
        // Un module qui attend encore après cela (minuteur, réseau) finira
        // plus tard ; son échec éventuel sera un rejet non traité.
        if let Err(promise) = outcome {
            outcome = Ok(self.module_outcome(promise).unwrap_or(Ok(())));
        }
        outcome.unwrap_or(Ok(())).map_err(|value| {
            let message = self.display(&value);
            EvalError::Thrown { value, message }
        })
    }

    /// Analyse et enregistre le module `id` et, récursivement, ses dépendances.
    fn load_module(&mut self, id: &JsStr, source: &str, depth: usize) -> JsResult<()> {
        if self.modules.contains_key(id) {
            return Ok(());
        }
        if self.modules.len() >= MAX_MODULES || depth > MAX_DEPTH {
            return Err(self.error("RangeError", "too many nested or loaded modules"));
        }
        let code = match prepared::take_module(source) {
            Ok(code) => code,
            Err(error) => {
                return Err(self.error("SyntaxError", &format!("module {id} : {}", error.message)));
            }
        };
        // La portée hérite de l'objet global : les noms libres y sont trouvés.
        let scope = self
            .heap
            .alloc(Object::new(Some(self.global), Kind::Ordinary));
        let meta = Value::Object(self.heap.alloc(Object::new(None, Kind::Ordinary)));
        self.set(&meta, "url", Value::String(JsStr::clone(id)))?;
        self.define_hidden(scope, "import.meta", meta);
        let props = &mut self.heap.get_mut(scope).props;
        // Liaisons de premier niveau, créées dès le chargement : les
        // `let`, `const` et classes en zone morte, les `var` à `undefined`.
        for name in &code.vars {
            props.insert(JsStr::clone(name), Property::data(Value::Undefined));
        }
        for name in &code.lexical {
            props.insert(JsStr::clone(name), Property::data(Value::Hole));
        }
        let info = Arc::clone(&code.info);
        self.modules.insert(
            JsStr::clone(id),
            ModuleRecord {
                scope,
                info: Arc::clone(&info),
                functions: Some(Arc::clone(&code.functions)),
                proto: Some(Arc::clone(&code.body)),
                deps: Vec::new(),
                state: ModuleState::Loaded,
                namespace: None,
                deferred_namespace: None,
                dfs_index: 0,
                dfs_ancestor: 0,
                cycle_root: None,
                async_rank: AsyncRank::Unset,
                capability: None,
                async_parents: Vec::new(),
                pending_async: 0,
            },
        );
        let mut deps = Vec::with_capacity(info.requests.len());
        for request in &info.requests {
            deps.push(self.load_request(request, id, depth + 1)?);
        }
        if let Some(record) = self.modules.get_mut(id) {
            record.deps = deps;
        }
        Ok(())
    }

    /// Installe les liaisons importées de tous les modules chargés mais pas
    /// encore liés.
    fn link_modules(&mut self) -> JsResult<()> {
        let pending: Vec<JsStr> = self
            .modules
            .iter()
            .filter(|(_, record)| matches!(record.state, ModuleState::Loaded))
            .map(|(id, _)| JsStr::clone(id))
            .collect();
        for id in &pending {
            let Some(record) = self.modules.get(id) else {
                continue;
            };
            let (scope, info, deps) = (record.scope, Arc::clone(&record.info), record.deps.clone());
            for import in &info.imports {
                let Some(dep) = deps.get(import.request) else {
                    return Err(self.type_error(&format!("module {id}: dependency not loaded")));
                };
                if import.phase == 1 {
                    return Err(self.error(
                        "SyntaxError",
                        &format!("import source: module '{dep}' has no source to provide"),
                    ));
                }
                let property = match &import.name {
                    None => Property {
                        slot: Slot::Data(Value::Object(
                            self.module_namespace_of(dep, import.phase == 2)?,
                        )),
                        writable: false,
                        enumerable: true,
                        configurable: false,
                    },
                    Some(name) => match self.resolve_export(dep, name, &mut Vec::new())? {
                        Resolved::Binding(source, local) => self.live_binding(source, &local),
                        Resolved::Missing => {
                            return Err(self.error(
                                "SyntaxError",
                                &format!("module '{dep}' does not export '{name}'"),
                            ));
                        }
                        Resolved::Ambiguous => {
                            return Err(self.error(
                                "SyntaxError",
                                &format!("module '{dep}' exports '{name}' in two ways"),
                            ));
                        }
                    },
                };
                self.heap
                    .get_mut(scope)
                    .props
                    .insert(JsStr::clone(&import.local), property);
            }
            // Les réexportations doivent aussi désigner un export existant.
            for (exported, _, _) in &info.indirect_exports {
                if !matches!(
                    self.resolve_export(id, exported, &mut Vec::new())?,
                    Resolved::Binding(..)
                ) {
                    return Err(self.error(
                        "SyntaxError",
                        &format!(
                            "module '{id}' re-exports '{exported}', which is missing or ambiguous"
                        ),
                    ));
                }
            }
        }
        // Les fonctions de premier niveau existent dès la liaison
        // (ECMA-262 §16.2.1.7.3.4, InitializeEnvironment).
        for id in &pending {
            let Some(record) = self.modules.get_mut(id) else {
                continue;
            };
            let scope = record.scope;
            if let Some(functions) = record.functions.take() {
                self.run_top_level(functions, Some(scope), Value::Undefined)?;
            }
        }
        for id in &pending {
            if let Some(record) = self.modules.get_mut(id) {
                record.state = ModuleState::Linked;
            }
        }
        Ok(())
    }

    /// Propriété accesseur qui lit `local` dans la portée `scope`.
    fn live_binding(&mut self, scope: ObjId, local: &JsStr) -> Property {
        let getter = self.new_native_data(
            import_getter,
            vec![Value::Object(scope), Value::String(JsStr::clone(local))],
        );
        Property {
            slot: Slot::Accessor {
                get: getter.as_object(),
                set: None,
            },
            writable: true,
            enumerable: true,
            configurable: false,
        }
    }

    /// Liaison que désigne l'export `name` du module `id` : portée et nom
    /// local, après avoir suivi les réexportations. `seen` coupe les cycles.
    fn resolve_export(
        &mut self,
        id: &JsStr,
        name: &JsStr,
        seen: &mut Vec<(JsStr, JsStr)>,
    ) -> JsResult<Resolved> {
        if seen.iter().any(|(i, n)| i == id && n == name) {
            return Ok(Resolved::Missing);
        }
        seen.push((JsStr::clone(id), JsStr::clone(name)));
        let Some(record) = self.modules.get(id) else {
            return Ok(Resolved::Missing);
        };
        let (scope, info, deps) = (record.scope, Arc::clone(&record.info), record.deps.clone());
        if let Some((_, local)) = info.local_exports.iter().find(|(n, _)| n == name) {
            // `import { a } from …; export { a }` désigne la liaison
            // d'origine, comme une réexportation.
            if let Some(import) = info.imports.iter().find(|i| i.local == *local)
                && import.phase == 0
                && let Some(dep) = deps.get(import.request)
            {
                return match &import.name {
                    Some(imported) => self.resolve_export(dep, imported, seen),
                    None => self.namespace_binding(dep),
                };
            }
            return Ok(Resolved::Binding(scope, JsStr::clone(local)));
        }
        if let Some((_, request, imported)) =
            info.indirect_exports.iter().find(|(n, _, _)| n == name)
        {
            let Some(dep) = deps.get(*request) else {
                return Ok(Resolved::Missing);
            };
            return match imported {
                Some(imported) => self.resolve_export(dep, imported, seen),
                None => self.namespace_binding(dep),
            };
        }
        if &**name == "default" {
            return Ok(Resolved::Missing);
        }
        // Plusieurs `export *` peuvent fournir le nom : ils doivent tous
        // désigner la même liaison.
        let mut found: Option<(ObjId, JsStr)> = None;
        for request in &info.star_exports {
            let Some(dep) = deps.get(*request) else {
                continue;
            };
            match self.resolve_export(dep, name, seen)? {
                Resolved::Ambiguous => return Ok(Resolved::Ambiguous),
                Resolved::Missing => {}
                Resolved::Binding(scope, local) => match &found {
                    None => found = Some((scope, local)),
                    Some((known_scope, known_local))
                        if *known_scope == scope && *known_local == local => {}
                    Some(_) => return Ok(Resolved::Ambiguous),
                },
            }
        }
        Ok(match found {
            Some((scope, local)) => Resolved::Binding(scope, local),
            None => Resolved::Missing,
        })
    }

    /// Liaison de l'espace de noms du module `id` (`export * as ns from`,
    /// `import * as ns` réexporté) : il est rangé dans la portée de ce
    /// module sous un nom qu'un script ne peut écrire, si bien que deux
    /// chemins vers le même espace de noms désignent la même liaison.
    fn namespace_binding(&mut self, id: &JsStr) -> JsResult<Resolved> {
        let namespace = self.module_namespace(id)?;
        let Some(scope) = self.modules.get(id).map(|record| record.scope) else {
            return Ok(Resolved::Missing);
        };
        let key: JsStr = JsStr::from("*ns*");
        if !self.heap.get(scope).props.contains_key(&key) {
            self.define_hidden(scope, &key, Value::Object(namespace));
        }
        Ok(Resolved::Binding(scope, key))
    }

    /// Noms exportés par le module `id`, réexportations en bloc comprises.
    fn export_names(&self, id: &JsStr, seen: &mut Vec<JsStr>, out: &mut Vec<JsStr>) {
        if seen.contains(id) {
            return;
        }
        seen.push(JsStr::clone(id));
        let Some(record) = self.modules.get(id) else {
            return;
        };
        let names = record
            .info
            .local_exports
            .iter()
            .map(|(name, _)| name)
            .chain(record.info.indirect_exports.iter().map(|(name, _, _)| name));
        for name in names {
            if !out.contains(name) {
                out.push(JsStr::clone(name));
            }
        }
        for request in &record.info.star_exports {
            if let Some(dep) = record.deps.get(*request) {
                let mut inner = Vec::new();
                self.export_names(dep, seen, &mut inner);
                for name in inner {
                    if &*name != "default" && !out.contains(&name) {
                        out.push(name);
                    }
                }
            }
        }
    }

    /// Objet espace de noms du module `id` (`import * as ns`), créé au
    /// premier besoin.
    fn module_namespace(&mut self, id: &JsStr) -> JsResult<ObjId> {
        self.module_namespace_of(id, false)
    }

    /// Espace de noms du module `id`. `deferred` : celui d'`import defer`,
    /// objet distinct, qui n'expose pas `then` et dont le premier usage
    /// d'une propriété évalue le module.
    fn module_namespace_of(&mut self, id: &JsStr, deferred: bool) -> JsResult<ObjId> {
        let known = self.modules.get(id).and_then(|r| {
            if deferred {
                r.deferred_namespace
            } else {
                r.namespace
            }
        });
        if let Some(namespace) = known {
            return Ok(namespace);
        }
        let namespace = self.heap.alloc(Object::new(None, Kind::Namespace));
        // Enregistré avant de résoudre les exports : un cycle d'importations
        // retrouve ce même objet.
        match self.modules.get_mut(id) {
            Some(record) if deferred => record.deferred_namespace = Some(namespace),
            Some(record) => record.namespace = Some(namespace),
            None => return Err(self.type_error(&format!("module '{id}' not loaded"))),
        }
        if deferred {
            self.deferred_namespaces.insert(namespace, JsStr::clone(id));
        }
        let mut names = Vec::new();
        self.export_names(id, &mut Vec::new(), &mut names);
        names.sort();
        for name in names {
            if deferred && &*name == "then" {
                continue;
            }
            // Un nom ambigu n'apparaît pas dans l'espace de noms.
            if let Resolved::Binding(scope, local) =
                self.resolve_export(id, &name, &mut Vec::new())?
            {
                let property = self.live_binding(scope, &local);
                self.heap.get_mut(namespace).props.insert(name, property);
            }
        }
        let tag = self.well_known.to_string_tag.clone();
        self.heap.get_mut(namespace).insert_prop(
            PropertyKey::Symbol(tag),
            Property {
                slot: Slot::Data(Value::string(if deferred {
                    "Deferred Module"
                } else {
                    "Module"
                })),
                writable: false,
                enumerable: false,
                configurable: false,
            },
        );
        self.heap.get_mut(namespace).extensible = false;
        Ok(namespace)
    }

    /// Relève dans `out`, pour le graphe d'un module différé, ce qui ne
    /// peut pas attendre son premier usage : les modules qui emploient
    /// `await` au premier niveau, que l'usage synchrone d'un espace de noms
    /// ne saurait lancer (`GatherAsynchronousTransitiveDependencies`).
    fn async_dependencies(&self, id: &JsStr, seen: &mut Vec<JsStr>, out: &mut Vec<JsStr>) {
        if seen.contains(id) {
            return;
        }
        seen.push(JsStr::clone(id));
        let Some(record) = self.modules.get(id) else {
            return;
        };
        if !matches!(record.state, ModuleState::Loaded | ModuleState::Linked) {
            return;
        }
        if record.info.has_top_level_await {
            if !out.contains(id) {
                out.push(JsStr::clone(id));
            }
            return;
        }
        for (index, dep) in record.deps.iter().enumerate() {
            if !record.info.defer_only(index) {
                self.async_dependencies(dep, seen, out);
            }
        }
    }

    /// Vrai si le module `id` ou l'une de ses dépendances est en cours
    /// d'évaluation.
    fn evaluating(&self, id: &JsStr, seen: &mut Vec<JsStr>) -> bool {
        if seen.contains(id) {
            return false;
        }
        seen.push(JsStr::clone(id));
        let Some(record) = self.modules.get(id) else {
            return false;
        };
        match record.state {
            ModuleState::Evaluating | ModuleState::EvaluatingAsync => true,
            ModuleState::Evaluated | ModuleState::Failed(_) => false,
            // Un module qui attendra ne peut pas s'évaluer d'un trait.
            ModuleState::Loaded | ModuleState::Linked if record.info.has_top_level_await => true,
            ModuleState::Loaded | ModuleState::Linked => {
                let deps = record.deps.clone();
                deps.iter().any(|dep| self.evaluating(dep, seen))
            }
        }
    }

    /// True if reading the property `key` may have to build something first
    /// (see [`Vm::touch_deferred`]).
    pub(crate) fn defers(&self, key: &str) -> bool {
        !self.deferred_namespaces.is_empty()
            || (key == "Temporal" && !self.lazy_temporal.is_empty())
    }

    /// Usage d'un espace de noms différé : `object` en est-il un, et `key`
    /// (`None` : l'énumération des clés) déclenche-t-elle l'évaluation de
    /// son module ? Ni un symbole ni `then` ne la déclenchent.
    ///
    /// # Errors
    /// `TypeError` si le module est en cours d'évaluation ; ce que lève le
    /// module.
    pub(crate) fn touch_deferred(&mut self, object: ObjId, key: Option<&str>) -> JsResult<()> {
        // `Temporal` se construit au premier usage de la propriété globale.
        if !self.lazy_temporal.is_empty()
            && matches!(key, None | Some("Temporal"))
            && self.lazy_temporal.contains(&object)
        {
            self.materialize_temporal(object)?;
        }
        if self.deferred_namespaces.is_empty() || key == Some("then") {
            return Ok(());
        }
        let Some(id) = self.deferred_namespaces.get(&object).cloned() else {
            return Ok(());
        };
        // Un identifiant d'objet réemployé n'est plus cet espace de noms.
        let live = self
            .modules
            .get(&id)
            .is_some_and(|record| record.deferred_namespace == Some(object));
        if !live {
            self.deferred_namespaces.remove(&object);
            return Ok(());
        }
        if self.evaluating(&id, &mut Vec::new()) {
            return Err(self.type_error(&format!("the deferred module '{id}' is being evaluated")));
        }
        self.evaluate_module_sync(&id)?;
        self.deferred_namespaces.remove(&object);
        Ok(())
    }

    /// `Evaluate` (ECMA-262 §16.2.1.5.3) : lance l'évaluation du module
    /// `id` et rend la promesse de sa fin, tenue aussitôt si rien dans son
    /// graphe n'attend.
    pub(crate) fn evaluate_module(&mut self, id: &JsStr) -> ObjId {
        let mut id = JsStr::clone(id);
        if let Some(record) = self.modules.get(&id)
            && matches!(
                record.state,
                ModuleState::EvaluatingAsync | ModuleState::Evaluated | ModuleState::Failed(_)
            )
            && let Some(root) = &record.cycle_root
        {
            id = JsStr::clone(root);
        }
        if let Some(known) = self.modules.get(&id).and_then(|record| record.capability) {
            return known;
        }
        let capability = self.new_promise();
        if let Some(record) = self.modules.get_mut(&id) {
            record.capability = Some(capability);
        }
        let mut stack = Vec::new();
        match self.inner_evaluation(&id, &mut stack, 0, 0) {
            Ok(_) => {
                let waits = self
                    .modules
                    .get(&id)
                    .is_some_and(|record| matches!(record.async_rank, AsyncRank::Rank(_)));
                if !waits {
                    self.settle(capability, false, Value::Undefined);
                }
            }
            Err(thrown) => {
                stack.push(JsStr::clone(&id));
                for failed in stack {
                    if let Some(record) = self.modules.get_mut(&failed) {
                        record.state = ModuleState::Failed(thrown.clone());
                        record.cycle_root = Some(JsStr::clone(&failed));
                    }
                }
                self.settle(capability, true, thrown);
            }
        }
        capability
    }

    /// `InnerModuleEvaluation` : évalue `id` après ses dépendances. `stack`
    /// porte les modules du parcours dont le cycle n'est pas encore clos,
    /// `index` le rang de la prochaine visite ; rend le rang suivant.
    fn inner_evaluation(
        &mut self,
        id: &JsStr,
        stack: &mut Vec<JsStr>,
        mut index: usize,
        depth: usize,
    ) -> JsResult<usize> {
        let Some(record) = self.modules.get_mut(id) else {
            return Err(self.type_error(&format!("module '{id}' not loaded")));
        };
        match &record.state {
            // Déjà évalué, ou en cours (cycle d'importations) : rien à faire.
            ModuleState::Evaluated | ModuleState::EvaluatingAsync | ModuleState::Evaluating => {
                return Ok(index);
            }
            ModuleState::Failed(thrown) => return Err(thrown.clone()),
            ModuleState::Loaded | ModuleState::Linked => {}
        }
        if depth > MAX_DEPTH {
            return Err(self.error("RangeError", "modules nested too deeply"));
        }
        record.state = ModuleState::Evaluating;
        record.dfs_index = index;
        record.dfs_ancestor = index;
        record.pending_async = 0;
        index += 1;
        let (info, deps) = (Arc::clone(&record.info), record.deps.clone());
        stack.push(JsStr::clone(id));
        // Une dépendance demandée seulement par `import defer` s'évalue à
        // son premier usage, sauf ce qui, dans son graphe, doit attendre.
        let mut required: Vec<JsStr> = Vec::new();
        for at in info.evaluation_order() {
            let Some(dep) = deps.get(at) else {
                continue;
            };
            if info.defer_only(at) {
                self.async_dependencies(dep, &mut Vec::new(), &mut required);
            } else if !required.contains(dep) {
                required.push(JsStr::clone(dep));
            }
        }
        for dep in &required {
            index = self.inner_evaluation(dep, stack, index, depth + 1)?;
            let Some(found) = self.modules.get(dep) else {
                continue;
            };
            // Dans le cycle en cours, la dépendance compte elle-même ;
            // sinon c'est la racine de son cycle qui dit où elle en est.
            let (awaited, ancestor) = if matches!(found.state, ModuleState::Evaluating) {
                (JsStr::clone(dep), Some(found.dfs_ancestor))
            } else {
                (
                    found
                        .cycle_root
                        .clone()
                        .unwrap_or_else(|| JsStr::clone(dep)),
                    None,
                )
            };
            let Some(awaited_record) = self.modules.get_mut(&awaited) else {
                continue;
            };
            if let ModuleState::Failed(thrown) = &awaited_record.state {
                return Err(thrown.clone());
            }
            let waits = matches!(awaited_record.async_rank, AsyncRank::Rank(_));
            if waits {
                awaited_record.async_parents.push(JsStr::clone(id));
            }
            if let Some(record) = self.modules.get_mut(id) {
                if let Some(ancestor) = ancestor {
                    record.dfs_ancestor = record.dfs_ancestor.min(ancestor);
                }
                if waits {
                    record.pending_async += 1;
                }
            }
        }
        let pending = self
            .modules
            .get(id)
            .map_or(0, |record| record.pending_async);
        if pending > 0 || info.has_top_level_await {
            self.module_async_rank += 1;
            let rank = self.module_async_rank;
            if let Some(record) = self.modules.get_mut(id) {
                record.async_rank = AsyncRank::Rank(rank);
            }
            if pending == 0 {
                self.execute_async_module(id);
            }
        } else {
            self.execute_module(id)?;
        }
        let closes_cycle = self
            .modules
            .get(id)
            .is_some_and(|record| record.dfs_ancestor == record.dfs_index);
        if closes_cycle {
            while let Some(member) = stack.pop() {
                if let Some(record) = self.modules.get_mut(&member) {
                    record.state = if matches!(record.async_rank, AsyncRank::Rank(_)) {
                        ModuleState::EvaluatingAsync
                    } else {
                        ModuleState::Evaluated
                    };
                    record.cycle_root = Some(JsStr::clone(id));
                }
                if member == *id {
                    break;
                }
            }
        }
        Ok(index)
    }

    /// Exécute le corps du module `id`, qui n'attend rien.
    fn execute_module(&mut self, id: &JsStr) -> JsResult<()> {
        let Some(record) = self.modules.get_mut(id) else {
            return Ok(());
        };
        let (scope, proto) = (record.scope, record.proto.take());
        if let Some(proto) = proto {
            // Dans un module, `this` vaut `undefined` au premier niveau.
            self.run_top_level(proto, Some(scope), Value::Undefined)?;
        }
        Ok(())
    }

    /// `ExecuteAsyncModule` : lance le corps du module `id`, qui emploie
    /// `await` ; la suite vient quand sa promesse est réglée.
    fn execute_async_module(&mut self, id: &JsStr) {
        let Some(record) = self.modules.get_mut(id) else {
            return;
        };
        let (scope, proto) = (record.scope, record.proto.take());
        let completion = match proto {
            Some(proto) => self.run_top_level(proto, Some(scope), Value::Undefined),
            None => Ok(Value::Undefined),
        };
        let promise = match completion {
            Ok(value) => self.promise_resolve(&value),
            Err(thrown) => {
                let promise = self.new_promise();
                self.settle(promise, true, thrown);
                promise
            }
        };
        let key = Value::String(JsStr::clone(id));
        let fulfilled = self.new_native_data(module_body_fulfilled, vec![key.clone()]);
        let rejected = self.new_native_data(module_body_rejected, vec![key]);
        self.promise_then(promise, fulfilled, rejected, None);
    }

    /// `AsyncModuleExecutionFulfilled` : le module `id` a fini d'attendre ;
    /// ceux qui n'attendaient plus que lui s'exécutent, dans l'ordre où
    /// leur évaluation avait commencé.
    fn async_module_fulfilled(&mut self, id: &JsStr) {
        let Some(record) = self.modules.get_mut(id) else {
            return;
        };
        if matches!(record.state, ModuleState::Failed(_)) {
            return;
        }
        record.async_rank = AsyncRank::Done;
        record.state = ModuleState::Evaluated;
        if let Some(capability) = record.capability {
            self.settle(capability, false, Value::Undefined);
        }
        let mut ready: Vec<(u64, JsStr)> = Vec::new();
        self.gather_ancestors(id, &mut ready);
        ready.sort_by_key(|(rank, _)| *rank);
        for (_, parent) in ready {
            let Some(record) = self.modules.get(&parent) else {
                continue;
            };
            if matches!(record.state, ModuleState::Failed(_)) {
                continue;
            }
            if record.info.has_top_level_await {
                self.execute_async_module(&parent);
                continue;
            }
            match self.execute_module(&parent) {
                Err(thrown) => self.async_module_rejected(&parent, &thrown),
                Ok(()) => {
                    let Some(record) = self.modules.get_mut(&parent) else {
                        continue;
                    };
                    record.async_rank = AsyncRank::Done;
                    record.state = ModuleState::Evaluated;
                    if let Some(capability) = record.capability {
                        self.settle(capability, false, Value::Undefined);
                    }
                }
            }
        }
    }

    /// `GatherAvailableAncestors` : ajoute à `ready` les modules qui
    /// attendaient `id` et n'attendent plus rien, avec leur rang.
    fn gather_ancestors(&mut self, id: &JsStr, ready: &mut Vec<(u64, JsStr)>) {
        let parents = self
            .modules
            .get(id)
            .map(|record| record.async_parents.clone())
            .unwrap_or_default();
        for parent in parents {
            if ready.iter().any(|(_, known)| *known == parent) {
                continue;
            }
            let root = self
                .modules
                .get(&parent)
                .and_then(|record| record.cycle_root.clone())
                .unwrap_or_else(|| JsStr::clone(&parent));
            let root_failed = self
                .modules
                .get(&root)
                .is_some_and(|record| matches!(record.state, ModuleState::Failed(_)));
            if root_failed {
                continue;
            }
            let Some(record) = self.modules.get_mut(&parent) else {
                continue;
            };
            record.pending_async = record.pending_async.saturating_sub(1);
            if record.pending_async > 0 {
                continue;
            }
            let rank = match record.async_rank {
                AsyncRank::Rank(rank) => rank,
                AsyncRank::Unset | AsyncRank::Done => 0,
            };
            let synchronous = !record.info.has_top_level_await;
            ready.push((rank, JsStr::clone(&parent)));
            if synchronous {
                self.gather_ancestors(&parent, ready);
            }
        }
    }

    /// `AsyncModuleExecutionRejected` : le module `id` a échoué en
    /// attendant ; ceux qui l'attendaient échouent avec lui.
    fn async_module_rejected(&mut self, id: &JsStr, thrown: &Value) {
        let Some(record) = self.modules.get_mut(id) else {
            return;
        };
        if matches!(record.state, ModuleState::Failed(_)) {
            return;
        }
        record.state = ModuleState::Failed(thrown.clone());
        record.async_rank = AsyncRank::Done;
        let parents = record.async_parents.clone();
        if let Some(capability) = record.capability {
            self.settle(capability, true, thrown.clone());
        }
        for parent in parents {
            self.async_module_rejected(&parent, thrown);
        }
    }
}
