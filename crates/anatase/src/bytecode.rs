//! Bytecode à registres, dans l'esprit d'Ignition (V8).
//!
//! Chaque fonction possède sa fenêtre de registres ; les instructions nomment
//! leurs opérandes par numéro de registre. Les sauts portent un index absolu
//! dans le code de la fonction.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};

use crate::ast::BinaryOp;
use crate::value::{JsStr, Value};

/// Numéro de registre dans la fenêtre de la fonction courante.
pub(crate) type Reg = u16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnaryKind {
    Neg,
    Plus,
    Not,
    BitNot,
    Typeof,
}

/// Origine d'une variable capturée, vue depuis la fonction qui la capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UpvalueDesc {
    /// Vrai : registre de la fonction englobante ; faux : variable déjà
    /// capturée par la fonction englobante.
    pub(crate) from_parent_register: bool,
    pub(crate) index: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FunctionKind {
    Normal,
    Arrow,
    Method,
    /// Constructeur de classe ; `derived` : la classe a une classe mère.
    ClassConstructor {
        derived: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    Nop,
    /// Alone in a function whose code was given back: compiles it again, then
    /// runs it.
    CompileAgain,
    /// Suspend la coroutine courante en rendant `src` (`yield`, `await`) ;
    /// à la reprise, la valeur transmise arrive dans `dst`.
    Yield {
        dst: Reg,
        src: Reg,
    },
    /// Comme `Yield`, mais pour `await` : la coroutine attend la promesse
    /// `src` au lieu de rendre une valeur à son appelant.
    Await {
        dst: Reg,
        src: Reg,
    },
    /// `dst = src ± 1` (`++`, `--`) ; `src` est déjà numérique (nombre ou
    /// `BigInt`).
    Step {
        dst: Reg,
        src: Reg,
        increment: bool,
    },
    /// Nouvelle clé de membre privé (`#x`), propre à cette évaluation de la classe.
    PrivateSymbol {
        dst: Reg,
        name: u32,
    },
    /// Itérateur asynchrone de `src` (`for await`, `yield*` async).
    AsyncIterStart {
        dst: Reg,
        src: Reg,
    },
    LoadConst {
        dst: Reg,
        index: u32,
    },
    LoadUndefined {
        dst: Reg,
    },
    LoadNull {
        dst: Reg,
    },
    LoadBool {
        dst: Reg,
        value: bool,
    },
    /// Marque une liaison `let` / `const` comme non initialisée.
    LoadHole {
        dst: Reg,
    },
    Move {
        dst: Reg,
        src: Reg,
    },
    LoadThis {
        dst: Reg,
    },
    LoadNewTarget {
        dst: Reg,
    },
    /// `import(src)` : promesse de l'espace de noms du module demandé.
    ImportCall {
        dst: Reg,
        src: Reg,
        /// Second argument d'`import()` (`undefined` s'il est absent).
        options: Reg,
        /// Phase : 0 `import()`, 1 `import.source()`, 2 `import.defer()`.
        source: u8,
    },
    /// Fonction en cours d'exécution (nom d'une expression de fonction nommée).
    LoadCallee {
        dst: Reg,
    },
    GetGlobal {
        dst: Reg,
        name: u32,
    },
    SetGlobal {
        name: u32,
        src: Reg,
    },
    /// Définit (ou redéfinit) une variable globale déclarée ; `declared` :
    /// par le `var` d'un script, et non par un `eval`.
    InitGlobal {
        name: u32,
        src: Reg,
        declared: bool,
    },
    /// `typeof nom` : ne lève pas d'erreur si le nom n'existe pas.
    TypeofGlobal {
        dst: Reg,
        name: u32,
    },
    GetUpvalue {
        dst: Reg,
        index: u16,
    },
    SetUpvalue {
        index: u16,
        src: Reg,
    },
    /// Ferme les variables capturées situées dans les registres ≥ `from`.
    CloseUpvalues {
        from: Reg,
    },
    /// Début d'un `yield*` : `base` reçoit l'itérateur de `src` et `base + 1`
    /// sa méthode `next`.
    DelegateStart {
        base: Reg,
        src: Reg,
    },
    /// Comme `DelegateStart`, pour un générateur async : l'itérateur est
    /// asynchrone (ou un itérateur synchrone adapté).
    DelegateStartAsync {
        base: Reg,
        src: Reg,
    },
    /// Première moitié d'un pas de `yield*` async : appelle la méthode de
    /// l'itérateur délégué ; le résultat (une promesse) va dans `base + 4`.
    /// `base + 5` et `base + 6` sont vrais si `return` est absent.
    DelegateCall {
        base: Reg,
    },
    /// Seconde moitié : interprète le résultat attendu, comme `DelegateStep`.
    DelegateFinish {
        base: Reg,
    },
    /// Un pas de `yield*`, sur sept registres consécutifs à partir de `base` :
    /// itérateur, `next`, valeur reçue, mode de reprise (0 `next`, 1 `throw`,
    /// 2 `return`), résultat, « délégué terminé », « retour demandé ».
    DelegateStep {
        base: Reg,
    },
    /// Avant toute liaison d'un script : `SyntaxError` si la déclaration
    /// globale `name` entre en collision avec une déclaration d'un script
    /// précédent. `lexical` : `let`, `const` ou `class` ; sinon `var` ou fonction.
    CheckGlobalDecl {
        name: u32,
        lexical: bool,
    },
    /// Crée la liaison lexicale globale `name`, non initialisée.
    DeclareLexical {
        name: u32,
    },
    /// Initialise la liaison lexicale globale `name` ; `constant` : `const`.
    InitLexical {
        name: u32,
        src: Reg,
        constant: bool,
    },
    /// `CanDeclareGlobalFunction` : `TypeError` si l'objet global ne peut pas
    /// recevoir la fonction `name`.
    CheckGlobalFunction {
        name: u32,
    },
    /// `var name` créé par un `eval` direct chez l'appelant : définit la
    /// propriété `name` de l'objet des variables d'`eval`, si elle manque.
    DefineVar {
        obj: Reg,
        name: u32,
    },
    /// Déclaration d'une fonction globale ; `declared` : par un script, et
    /// non par un `eval`.
    InitGlobalFunction {
        name: u32,
        src: Reg,
        declared: bool,
    },
    /// Objet des morceaux d'un gabarit étiqueté : le même à chaque
    /// évaluation du même gabarit.
    TemplateObject {
        dst: Reg,
        index: u32,
    },
    /// Appel écrit `eval(…)` : si la fonction appelée est bien `eval`, le
    /// code est évalué dans la portée de l'appelant décrite par le site
    /// `site` ; sinon c'est un appel ordinaire.
    DirectEval {
        dst: Reg,
        callee: Reg,
        first: Reg,
        argc: u16,
        site: u16,
    },
    /// `{ __proto__: src }` : `src` devient le prototype de `obj` s'il est un
    /// objet ou `null` ; toute autre valeur est ignorée.
    SetProto {
        obj: Reg,
        src: Reg,
    },
    /// `TypeError` si `src` n'est pas un objet (résultat de `return()` d'un
    /// itérateur asynchrone).
    RequireObject {
        src: Reg,
    },
    /// `ToObject` : `TypeError` pour `null` et `undefined`.
    ToObject {
        dst: Reg,
        src: Reg,
    },
    /// Dans un `with` : `dst` reçoit vrai si l'objet `obj` fournit la
    /// liaison `name` (propriété présente et non masquée par
    /// `Symbol.unscopables`).
    WithHas {
        dst: Reg,
        obj: Reg,
        name: u32,
    },
    /// Lève `ReferenceError` si le registre est encore non initialisé.
    CheckInit {
        src: Reg,
        name: u32,
    },
    ThrowConstAssign {
        name: u32,
    },
    GetProp {
        dst: Reg,
        obj: Reg,
        name: u32,
    },
    SetProp {
        obj: Reg,
        name: u32,
        src: Reg,
    },
    GetElem {
        dst: Reg,
        obj: Reg,
        key: Reg,
    },
    SetElem {
        obj: Reg,
        key: Reg,
        src: Reg,
    },
    DeleteProp {
        dst: Reg,
        obj: Reg,
        name: u32,
    },
    DeleteElem {
        dst: Reg,
        obj: Reg,
        key: Reg,
    },
    /// Base de `super` : le prototype de l'objet d'attache de la fonction
    /// (`null` s'il n'en a pas), lu avant que la clé ne soit convertie.
    SuperBase {
        dst: Reg,
    },
    /// `super[key]` : recherche à partir de `base`, avec `this` pour
    /// receveur.
    GetSuper {
        dst: Reg,
        base: Reg,
        key: Reg,
    },
    /// `delete nom` sur une liaison globale : supprime la propriété de
    /// l'objet global (`false` si elle n'est pas configurable, ou si le nom
    /// est une liaison lexicale).
    DeleteGlobal {
        dst: Reg,
        name: u32,
    },
    /// Lève une `ReferenceError` dont le message est la constante `message`.
    ThrowReference {
        message: u32,
    },
    /// Appel en position terminale (`return f(…)` en mode strict) : comme
    /// `Call`, mais le cadre courant est remplacé par celui de la fonction
    /// appelée quand c'est possible (ECMA-262 §15.10, appels terminaux).
    TailCall {
        dst: Reg,
        callee: Reg,
        this: Reg,
        first: Reg,
        argc: u16,
    },
    /// Champ de classe : définit `obj[key]` (un champ privé ne se définit
    /// qu'une fois ; un champ public refusé lève `TypeError`).
    DefineField {
        obj: Reg,
        key: Reg,
        src: Reg,
    },
    /// Installe sur `obj` la méthode privée `func` (`kind` 0), ou
    /// l'accesseur privé de lecture (1) ou d'écriture (2).
    InitPrivate {
        obj: Reg,
        key: Reg,
        func: Reg,
        kind: u8,
    },
    /// `super[key] = src` : écriture à partir de `base`, avec `this` pour
    /// receveur.
    SetSuper {
        base: Reg,
        key: Reg,
        src: Reg,
    },
    /// Prépare `obj[key] op= …` : `obj` ne doit être ni `null` ni
    /// `undefined`, et une clé objet est convertie une seule fois.
    KeyOnce {
        obj: Reg,
        key: Reg,
    },
    NewObject {
        dst: Reg,
    },
    NewArray {
        dst: Reg,
    },
    ArrayPush {
        array: Reg,
        src: Reg,
    },
    ArrayHole {
        array: Reg,
    },
    ArraySpread {
        array: Reg,
        src: Reg,
    },
    /// Copie les propriétés propres énumérables de `src` dans `obj`.
    ObjectSpread {
        obj: Reg,
        src: Reg,
    },
    InitProp {
        obj: Reg,
        name: u32,
        src: Reg,
    },
    InitElem {
        obj: Reg,
        key: Reg,
        src: Reg,
    },
    /// `using` : crée la pile de ressources d'une portée.
    UsingStack {
        dst: Reg,
    },
    /// `using x = src` : inscrit la ressource dans la pile.
    UsingAdd {
        stack: Reg,
        src: Reg,
        is_async: bool,
    },
    /// Libère les ressources de la pile, de la dernière à la première ;
    /// `error` est l'exception en cours si `has_error`. `dst` reçoit la
    /// promesse à attendre quand la libération est asynchrone.
    UsingDispose {
        dst: Reg,
        stack: Reg,
        error: Reg,
        has_error: bool,
        is_async: bool,
    },
    /// Nomme d'après `key` la fonction anonyme `func` (clé calculée d'un
    /// littéral d'objet).
    NameMember {
        func: Reg,
        key: Reg,
    },
    /// Méthode de classe : propriété non énumérable.
    InitMethod {
        obj: Reg,
        key: Reg,
        func: Reg,
    },
    InitGetter {
        obj: Reg,
        key: Reg,
        func: Reg,
        enumerable: bool,
    },
    InitSetter {
        obj: Reg,
        key: Reg,
        func: Reg,
        enumerable: bool,
    },
    Binary {
        op: BinaryOp,
        dst: Reg,
        left: Reg,
        right: Reg,
    },
    Unary {
        op: UnaryKind,
        dst: Reg,
        src: Reg,
    },
    /// Conversion en nombre (`++`, `--`).
    ToNumber {
        dst: Reg,
        src: Reg,
    },
    /// Conversion en chaîne (gabarits).
    ToString {
        dst: Reg,
        src: Reg,
    },
    /// Conversion en clé de propriété (clés calculées).
    ToPropertyKey {
        dst: Reg,
        src: Reg,
    },
    Jump {
        target: u32,
    },
    JumpIfFalse {
        src: Reg,
        target: u32,
    },
    JumpIfTrue {
        src: Reg,
        target: u32,
    },
    JumpIfNullish {
        src: Reg,
        target: u32,
    },
    JumpIfNotNullish {
        src: Reg,
        target: u32,
    },
    JumpIfNotUndefined {
        src: Reg,
        target: u32,
    },
    Closure {
        dst: Reg,
        index: u32,
    },
    /// Appel : arguments dans `argc` registres consécutifs à partir de `first`.
    Call {
        dst: Reg,
        callee: Reg,
        this: Reg,
        first: Reg,
        argc: u16,
    },
    /// Appel dont les arguments sont dans le tableau `args`.
    CallSpread {
        dst: Reg,
        callee: Reg,
        this: Reg,
        args: Reg,
    },
    New {
        dst: Reg,
        callee: Reg,
        first: Reg,
        argc: u16,
    },
    NewSpread {
        dst: Reg,
        callee: Reg,
        args: Reg,
    },
    SuperCall {
        dst: Reg,
        args: Reg,
    },
    Return {
        src: Reg,
    },
    Throw {
        src: Reg,
    },
    /// Installe un gestionnaire : en cas d'exception, saute à `target` avec
    /// la valeur levée dans `reg`.
    PushHandler {
        target: u32,
        reg: Reg,
    },
    PopHandler,
    /// Itérateur sur les clés énumérables (`for…in`).
    ForInStart {
        dst: Reg,
        obj: Reg,
    },
    /// `IteratorClose` : appelle `return()` sur un itérateur que l'on quitte
    /// avant son épuisement. `quiet` : la sortie est due à une exception, les
    /// erreurs de `return()` sont ignorées.
    IterClose {
        iter: Reg,
        quiet: bool,
    },
    /// Itérateur sur les valeurs (`for…of`, déstructuration, décomposition).
    IterStart {
        dst: Reg,
        src: Reg,
    },
    /// Valeur suivante, ou saut à `done` quand l'itérateur est épuisé.
    IterNext {
        dst: Reg,
        iter: Reg,
        done: u32,
    },
    /// Reads the first `count` elements of the array `src` in `first` and the
    /// registers after it, when going through its iterator would give the same
    /// without running a script. Jumps to `target` otherwise.
    Unpack {
        first: Reg,
        src: Reg,
        count: Reg,
        target: u32,
    },
    /// Valeur suivante, ou `undefined` quand l'itérateur est épuisé.
    IterNextOrUndefined {
        dst: Reg,
        iter: Reg,
    },
    /// Tableau des valeurs restantes.
    IterRest {
        dst: Reg,
        iter: Reg,
    },
    /// Tableau des arguments reçus à partir de l'index `from`.
    RestArgs {
        dst: Reg,
        from: u16,
    },
    /// Objet `arguments`.
    Arguments {
        dst: Reg,
    },
    RegExp {
        dst: Reg,
        pattern: u32,
        flags: u32,
    },
    /// Relie un constructeur de classe à son prototype (créé dans `proto`) et
    /// à sa classe mère éventuelle.
    MakeClass {
        ctor: Reg,
        proto: Reg,
        parent: Option<Reg>,
    },
    SetHome {
        func: Reg,
        home: Reg,
    },
    SetFields {
        ctor: Reg,
        func: Reg,
    },
}

impl Op {
    /// Fixe la cible d'un saut émis avec une cible provisoire.
    pub(crate) fn set_target(&mut self, new_target: u32) {
        match self {
            Self::Jump { target }
            | Self::JumpIfFalse { target, .. }
            | Self::JumpIfTrue { target, .. }
            | Self::JumpIfNullish { target, .. }
            | Self::JumpIfNotNullish { target, .. }
            | Self::JumpIfNotUndefined { target, .. }
            | Self::Unpack { target, .. }
            | Self::PushHandler { target, .. }
            | Self::IterNext { done: target, .. } => *target = new_target,
            _ => {}
        }
    }
}

/// Site d'un appel `eval(…)` : ce que le code évalué voit de l'appelant.
/// Chaque liaison porte son nom, son emplacement et sa nature (un code
/// propre au compilateur).
#[derive(Clone, Debug)]
pub(crate) struct EvalSite {
    /// Liaisons de la fonction appelante : registre.
    pub(crate) locals: Vec<(JsStr, Reg, u8)>,
    /// Liaisons des fonctions englobantes : index de capture de l'appelant.
    pub(crate) upvalues: Vec<(JsStr, u16, u8)>,
    /// L'appel est écrit dans du code strict.
    pub(crate) strict: bool,
    /// L'appelant est le code de premier niveau d'un script : les `var` du
    /// code évalué sont globaux.
    pub(crate) top_level: bool,
    /// L'appelant est dans une méthode : `super.x` est permis.
    pub(crate) in_method: bool,
    /// L'appel est écrit dans l'initialiseur d'un champ de classe ou un bloc
    /// `static` : `arguments` y est interdit.
    pub(crate) in_field_init: bool,
    /// L'appel est écrit dans l'initialisation des paramètres d'une
    /// fonction : noms qui y sont liés (paramètres, `arguments`), que le
    /// code évalué ne peut pas déclarer.
    pub(crate) params: Vec<JsStr>,
    /// Liaisons lexicales (`let`, `const`, classe) de la fonction
    /// appelante visibles à l'appel, hors paramètre simple d'un `catch` :
    /// un `var` du code évalué ne peut pas les redéclarer.
    pub(crate) lexical: Vec<JsStr>,
}

/// Morceaux d'un gabarit étiqueté : interprétés, puis bruts.
pub(crate) type TemplateSite = (Vec<Option<JsStr>>, Vec<JsStr>);

/// What it takes to compile a function again from its own text, once its code
/// was given back (see [`crate::heap::Heap::drop_idle_code`]).
#[derive(Debug)]
pub(crate) struct Recipe {
    /// The variables it captures, in the order of its closures: name, and
    /// nature as in an [`EvalSite`].
    pub(crate) captures: Box<[(JsStr, u8)]>,
    /// Function expression whose own name is visible in its body.
    pub(crate) bind_self: bool,
    /// Code of a module.
    pub(crate) module: bool,
}

/// Fonction compilée, partagée par toutes les fermetures créées à partir d'elle.
#[derive(Debug)]
pub(crate) struct FunctionProto {
    /// Texte source (`Function.prototype.toString`).
    pub(crate) source: Option<crate::ast::SourceSpan>,
    pub(crate) name: JsStr,
    /// Nombre de paramètres formels.
    pub(crate) param_count: u16,
    /// Propriété `length` : paramètres qui précèdent le premier paramètre à
    /// valeur par défaut.
    pub(crate) length: u16,
    /// Taille de la fenêtre de registres.
    pub(crate) registers: u16,
    pub(crate) code: Vec<Op>,
    /// Constantes : nombres et chaînes uniquement (aucune référence au tas).
    pub(crate) constants: Vec<Value>,
    pub(crate) functions: Vec<Arc<FunctionProto>>,
    /// Gabarits étiquetés : morceaux interprétés (`None` : échappement
    /// invalide) et bruts.
    pub(crate) templates: Vec<TemplateSite>,
    /// Sites des appels `eval(…)` de la fonction.
    pub(crate) eval_sites: Vec<Arc<EvalSite>>,
    pub(crate) upvalues: Vec<UpvalueDesc>,
    pub(crate) kind: FunctionKind,
    /// Fonction async : l'appel rend une promesse.
    pub(crate) is_async: bool,
    /// Générateur : l'appel rend un objet générateur.
    pub(crate) is_generator: bool,
    /// Code en mode strict : une écriture refusée lève `TypeError` et `this`
    /// n'est pas converti en objet.
    pub(crate) strict: bool,
    /// Les éléments de `arguments` sont liés aux paramètres : fonction non
    /// stricte dont les paramètres sont de simples identifiants distincts.
    pub(crate) mapped_arguments: bool,
    /// Le code lit les arguments reçus au-delà des registres de ses
    /// paramètres (`arguments`, paramètre de reste, `eval` direct) : l'appel
    /// doit alors en garder la liste dans le cadre.
    pub(crate) needs_args: bool,
    /// Vrai si l'objet `arguments` de la fonction porte `callee` (fonction
    /// non stricte aux paramètres simples) ; sinon y lire `callee` lève
    /// `TypeError`.
    pub(crate) arguments_callee: bool,
    /// An arrow function in which nothing reads what it has from the function
    /// around it: `this`, `new.target`, `super`.
    pub(crate) plain_arrow: bool,
    /// `None` if the code must stay: see [`Recipe`].
    pub(crate) recipe: Option<Arc<Recipe>>,
    /// The code, or that of a function it contains, holds something that has
    /// to stay the same object: the strings of a tagged template, an `eval`.
    pub(crate) pinned: bool,
    /// Period (see [`crate::heap::Heap::periods`]) in which the function was last called.
    pub(crate) used: AtomicU32,
    /// Periods without a call after which the code is given back.
    pub(crate) patience: u32,
    /// For a function whose code was given back: the one compiled again since.
    pub(crate) again: Option<Box<Mutex<Weak<FunctionProto>>>>,
}

impl FunctionProto {
    /// Periods a function stays without a call before its code goes.
    pub(crate) const PATIENCE: u32 = 2;

    /// Characters of a function whose code always stays: compiling a longer
    /// one again would hold the page up.
    pub(crate) const LONG: usize = 50_000;

    /// The same function without its code: a call compiles it again.
    pub(crate) fn without_code(&self) -> Self {
        Self {
            source: self.source.clone(),
            name: JsStr::clone(&self.name),
            param_count: self.param_count,
            length: self.length,
            registers: self.registers,
            code: vec![Op::CompileAgain],
            constants: Vec::new(),
            functions: Vec::new(),
            templates: Vec::new(),
            eval_sites: Vec::new(),
            upvalues: Vec::new(),
            kind: self.kind,
            is_async: self.is_async,
            is_generator: self.is_generator,
            strict: self.strict,
            mapped_arguments: self.mapped_arguments,
            needs_args: self.needs_args,
            arguments_callee: self.arguments_callee,
            plain_arrow: self.plain_arrow,
            recipe: self.recipe.clone(),
            pinned: false,
            used: AtomicU32::new(self.used.load(Ordering::Relaxed)),
            patience: self.patience,
            again: Some(Box::default()),
        }
    }

    /// Vrai si la fonction peut être appelée avec `new`.
    pub(crate) fn is_constructor(&self) -> bool {
        matches!(
            self.kind,
            FunctionKind::Normal | FunctionKind::ClassConstructor { .. }
        ) && !self.is_async
            && !self.is_generator
    }

    /// Vrai si la fonction porte une propriété `prototype` : constructeurs
    /// et générateurs (prototype de leurs objets générateurs).
    pub(crate) fn has_prototype(&self) -> bool {
        self.is_constructor() || self.is_generator
    }

    /// Vrai si l'appel crée une coroutine (générateur ou fonction async) au
    /// lieu d'exécuter le corps.
    pub(crate) fn is_coroutine(&self) -> bool {
        self.is_async || self.is_generator
    }
}
