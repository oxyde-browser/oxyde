//! Fonctions de comparaison `min()`, `max()` et `clamp()`.
//!
//! Une somme de longueurs (`calc(100% - 20px)`) tient dans un
//! [`Linear`] ; une comparaison entre unités différentes
//! (`min(100%, 600px)`, `clamp(1rem, 2.5vw, 2rem)`) ne se réduit pas avant
//! de connaître la taille de police, la fenêtre ou le bloc conteneur. Elle
//! est gardée sous forme d'arbre ([`Expr`]) dans une table commune, et les
//! longueurs n'en portent que l'identifiant ([`MathId`]) : elles restent
//! copiables.
//!
//! LIMITES : la table ne rend jamais ses entrées. Les expressions y sont
//! dédoublonnées ; il y en a une par expression distincte des feuilles de
//! style, plus une par valeur calculée distincte de celles qui gardent un
//! pourcentage.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::style::Size;
use crate::values::Linear;

/// Expression de longueur qui ne se réduit pas à une somme.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Expr {
    /// Somme de longueurs.
    Leaf(Linear),
    /// Somme pondérée d'expressions.
    Sum(Vec<(f32, Expr)>),
    /// La plus petite des expressions.
    Min(Vec<Expr>),
    /// La plus grande des expressions.
    Max(Vec<Expr>),
}

/// Unité d'une somme qui n'en a qu'une, et son coefficient ; `None` pour
/// l'unité si la somme est nulle (elle se compare alors à toutes).
fn sole_unit(linear: &Linear) -> Option<(Option<usize>, f32)> {
    if linear.has_percent {
        return None;
    }
    let parts = [
        linear.px, linear.em, linear.rem, linear.vw, linear.vh, linear.cqw, linear.cqh,
    ];
    let mut found = None;
    for (unit, value) in parts.into_iter().enumerate() {
        if value != 0.0 {
            if found.is_some() {
                return None;
            }
            found = Some((Some(unit), value));
        }
    }
    Some(found.unwrap_or((None, 0.0)))
}

fn with_unit(unit: usize, value: f32) -> Linear {
    let mut linear = Linear::default();
    match unit {
        0 => linear.px = value,
        1 => linear.em = value,
        2 => linear.rem = value,
        3 => linear.vw = value,
        4 => linear.vh = value,
        5 => linear.cqw = value,
        _ => linear.cqh = value,
    }
    linear
}

impl Expr {
    /// L'expression multipliée par `factor`.
    pub(crate) fn scale(self, factor: f32) -> Self {
        match self {
            Self::Leaf(linear) => Self::Leaf(linear.scale(factor)),
            Self::Sum(terms) => Self::Sum(
                terms
                    .into_iter()
                    .map(|(coefficient, term)| (coefficient * factor, term))
                    .collect(),
            ),
            other => Self::Sum(vec![(factor, other)]),
        }
    }

    /// `self + sign × other`.
    pub(crate) fn add(self, other: Self, sign: f32) -> Self {
        let mut leaf: Option<Linear> = None;
        let mut terms = Vec::new();
        for (factor, expr) in [(1.0, self), (sign, other)] {
            let parts = match expr {
                Self::Sum(parts) => parts,
                single => vec![(1.0, single)],
            };
            for (coefficient, part) in parts {
                match part {
                    Self::Leaf(linear) => {
                        let scaled = linear.scale(coefficient * factor);
                        leaf = Some(leaf.map_or(scaled, |sum| sum.combine(scaled, 1.0)));
                    }
                    other => terms.push((coefficient * factor, other)),
                }
            }
        }
        if terms.is_empty() {
            return Self::Leaf(leaf.unwrap_or_default());
        }
        if let Some(linear) = leaf {
            terms.push((1.0, Self::Leaf(linear)));
        }
        Self::Sum(terms)
    }

    /// La plus petite (`smallest`) ou la plus grande des expressions
    /// `args`, réduite à une somme quand elles ont toutes la même unité.
    pub(crate) fn extreme(args: Vec<Self>, smallest: bool) -> Self {
        let mut unit = None;
        let mut best: Option<f32> = None;
        let mut comparable = true;
        for arg in &args {
            let Self::Leaf(linear) = arg else {
                comparable = false;
                break;
            };
            let Some((own, value)) = sole_unit(linear) else {
                comparable = false;
                break;
            };
            if own.is_some() && unit.is_some() && own != unit {
                comparable = false;
                break;
            }
            unit = unit.or(own);
            best = Some(best.map_or(
                value,
                |b| if smallest { b.min(value) } else { b.max(value) },
            ));
        }
        match (comparable, best) {
            (true, Some(value)) => Self::Leaf(with_unit(unit.unwrap_or(0), value)),
            _ if args.len() == 1 => args
                .into_iter()
                .next()
                .unwrap_or(Self::Leaf(Linear::default())),
            _ if smallest => Self::Min(args),
            _ => Self::Max(args),
        }
    }

    /// Valeur de l'expression, `leaf` donnant celle d'une somme.
    fn eval(&self, leaf: &dyn Fn(&Linear) -> f32) -> f32 {
        match self {
            Self::Leaf(linear) => leaf(linear),
            Self::Sum(terms) => terms
                .iter()
                .map(|(coefficient, term)| coefficient * term.eval(leaf))
                .sum(),
            Self::Min(args) => args
                .iter()
                .map(|arg| arg.eval(leaf))
                .fold(f32::INFINITY, f32::min),
            Self::Max(args) => args
                .iter()
                .map(|arg| arg.eval(leaf))
                .fold(f32::NEG_INFINITY, f32::max),
        }
    }

    /// La même expression, ses sommes remplacées par `leaf`, puis réduite.
    fn map(&self, leaf: &dyn Fn(&Linear) -> Linear) -> Self {
        match self {
            Self::Leaf(linear) => Self::Leaf(leaf(linear)),
            Self::Sum(terms) => terms
                .iter()
                .fold(Self::Leaf(Linear::default()), |sum, (coefficient, term)| {
                    sum.add(term.map(leaf), *coefficient)
                }),
            Self::Min(args) => Self::extreme(args.iter().map(|arg| arg.map(leaf)).collect(), true),
            Self::Max(args) => Self::extreme(args.iter().map(|arg| arg.map(leaf)).collect(), false),
        }
    }

    fn has_percent(&self) -> bool {
        match self {
            Self::Leaf(linear) => linear.has_percent,
            Self::Sum(terms) => terms.iter().any(|(_, term)| term.has_percent()),
            Self::Min(args) | Self::Max(args) => args.iter().any(Self::has_percent),
        }
    }

    /// Clé de dédoublonnage : l'arbre à plat, les flottants bit à bit.
    fn key(&self, out: &mut Vec<u32>) {
        let count = |len: usize| u32::try_from(len).unwrap_or(u32::MAX);
        match self {
            Self::Leaf(l) => {
                out.push(0);
                out.extend(
                    [l.px, l.em, l.rem, l.percent, l.vw, l.vh, l.cqw, l.cqh].map(f32::to_bits),
                );
                out.push(u32::from(l.has_percent));
            }
            Self::Sum(terms) => {
                out.extend([1, count(terms.len())]);
                for (coefficient, term) in terms {
                    out.push(coefficient.to_bits());
                    term.key(out);
                }
            }
            Self::Min(args) | Self::Max(args) => {
                out.extend([
                    if matches!(self, Self::Min(_)) { 2 } else { 3 },
                    count(args.len()),
                ]);
                for arg in args {
                    arg.key(out);
                }
            }
        }
    }
}

#[derive(Default)]
struct Table {
    exprs: Vec<Arc<Expr>>,
    index: HashMap<Vec<u32>, u32>,
}

static TABLE: LazyLock<Mutex<Table>> = LazyLock::new(Mutex::default);

/// Identifiant d'une expression `min()`, `max()` ou `clamp()` gardée pour
/// plus tard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MathId(u32);

impl MathId {
    /// Range `expr` dans la table, ou retrouve celle qui lui est égale.
    pub(crate) fn intern(expr: Expr) -> Self {
        let mut key = Vec::new();
        expr.key(&mut key);
        let mut table = TABLE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = table.index.get(&key) {
            return Self(*id);
        }
        let id = u32::try_from(table.exprs.len()).unwrap_or(u32::MAX);
        table.exprs.push(Arc::new(expr));
        table.index.insert(key, id);
        Self(id)
    }

    pub(crate) fn expr(self) -> Arc<Expr> {
        let table = TABLE.lock().unwrap_or_else(PoisonError::into_inner);
        table
            .exprs
            .get(self.0 as usize)
            .cloned()
            .unwrap_or_else(|| Arc::new(Expr::Leaf(Linear::default())))
    }

    /// Valeur en pixels pour un bloc conteneur de `base` pixels, les
    /// longueurs relatives à la police et à la fenêtre étant déjà résolues.
    #[must_use]
    pub fn resolve(self, base: f32) -> f32 {
        self.expr()
            .eval(&|linear| linear.px + base * linear.percent / 100.0)
    }

    /// Valeur en pixels pour une police de `em` pixels, celle de la racine
    /// de `rem` pixels et une fenêtre de `viewport` pixels ; `None` si
    /// l'expression dépend d'un pourcentage.
    #[must_use]
    pub fn evaluate(
        self,
        em: f32,
        rem: f32,
        viewport: (f32, f32),
        container: &dyn Fn() -> (f32, f32),
    ) -> Option<f32> {
        let expr = self.expr();
        (!expr.has_percent())
            .then(|| expr.eval(&|linear| linear.absolute(em, rem, viewport, container)))
    }

    /// Valeur calculée : les unités relatives à la police et à la fenêtre
    /// sont résolues, il ne reste que des pixels et des pourcentages.
    pub(crate) fn compute(
        self,
        em: f32,
        rem: f32,
        viewport: (f32, f32),
        container: &dyn Fn() -> (f32, f32),
    ) -> Size {
        let computed = self.expr().map(&|linear| Linear {
            px: linear.absolute(em, rem, viewport, container),
            percent: linear.percent,
            has_percent: linear.has_percent,
            ..Linear::default()
        });
        match computed {
            Expr::Leaf(linear) if !linear.has_percent => Size::Px(linear.px),
            Expr::Leaf(linear) => Size::Calc {
                px: linear.px,
                percent: linear.percent,
            },
            other => Size::Math(Self::intern(other)),
        }
    }
}
