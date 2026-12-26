# Sécurité

## État

Rutilium est en cours de développement et **n'est pas prêt à lire du contenu hostile** : le bac à
sable n'est pas un `AppContainer`, le fournisseur cryptographique de TLS est une préversion non
auditée, la révocation des certificats n'est contrôlée que pour le certificat du serveur (par
CRL, en échec doux, intermédiaires non contrôlés) et il n'y a pas de mises à jour automatiques. Ces limites sont connues et suivies à l'étape K de la
[feuille de route](docs/FEUILLE-DE-ROUTE.md) : inutile de les signaler.

Seule la branche principale reçoit des corrections ; les préversions publiées ne sont pas
corrigées après coup.

## Signaler une faille

Ne l'écrivez pas dans une issue publique. Utilisez le signalement privé de GitHub : onglet
**Security** du dépôt, puis **Report a vulnerability**.

Indiquez la version ou le commit, la façon de reproduire (une page d'essai minimale est
l'idéal) et ce qu'un attaquant en obtient. Sont particulièrement utiles :

- une sortie du bac à sable d'un processus de rendu, ou un contournement de l'isolation des sites ;
- une page qui lit un fichier local ou les données d'un autre site ;
- un plantage ou une allocation non bornée provoqués par une entrée du réseau ou un message
  entre processus ;
- un certificat invalide accepté.

Le projet n'a pas de programme de récompense.
