# Questions fréquentes

**Puis-je m'en servir tous les jours ?**
Pas encore. Une partie des sites courants ne s'affiche pas correctement, les cookies ne
survivent pas à la fermeture et le bac à sable n'est pas terminé.

**Est-ce un dérivé de Chromium ou de Firefox ?**
Non. Rutilium reprend le découpage de Chromium, mais tout le code est écrit en Rust, moteur
JavaScript compris. Il s'appuie sur des bibliothèques Rust existantes pour le texte (Parley,
HarfRust, ICU4X), la rastérisation (Vello, wgpu) et TLS (rustls).

**Pourquoi « 100 % Rust » ?**
Pour qu'aucune dépendance C ou C++ compilée n'entre dans le navigateur. Les seules exceptions
sont les API du système.

**Sur quels systèmes tourne-t-il ?**
Windows seulement, pour l'instant.

**Les extensions de Chrome fonctionneront-elles ?**
Non. Le choix fait est celui d'extensions en WebAssembly, avec une API DOM native et une
sécurité par capacités. Rien n'en est encore livré.

**Où sont les chiffres ?**
Dans le dépôt : voir [Conformité et mesures](Conformite-et-mesures).

**Sous quelle licence ?**
BSD à trois clauses.
