//! Boucle d'événements (HTML Standard §8.1.7) : ce que toute tâche a en
//! commun, qu'elle vienne d'un script, d'un minuteur, d'un événement ou de
//! l'hôte (demain, une extension Wasm).
//!
//! Une tâche s'exécute sur le document prêté par la page
//! ([`super::ScriptEngine`]), puis passe par le point de contrôle des
//! micro-tâches. À l'intérieur d'une tâche qui enchaîne plusieurs rappels
//! (minuteurs échus, événements d'une image), chaque rappel est suivi du
//! même point de contrôle.

use anatase::Vm;

use super::{mutation, reactions};

/// Point de contrôle des micro-tâches : réactions de promesses, file de
/// secours des réactions d'éléments personnalisés, puis remise aux
/// observateurs de mutation. Un document modifié sans passer par le moteur
/// de scripts (tâche de l'hôte) est rattrapé ici.
pub(super) fn checkpoint(vm: &mut Vm) {
    // La file de secours d'abord : une insertion met sa réaction en file
    // avant de consigner sa mutation (DOM Standard, « insert »).
    reactions::run_backup(vm);
    vm.run_microtasks();
    reactions::run_backup(vm);
    vm.run_microtasks();
    mutation::deliver(vm);
    super::announce_toggled(vm);
}
