# Publier une version

## Numéros

- Tant que le palier alpha de la [feuille de route](FEUILLE-DE-ROUTE.md) n'est pas atteint :
  préversions `v0.1.0-alpha.N`, publiées comme « pre-release » sur GitHub.
- Le palier alpha atteint donne `v0.1.0` ; le palier bêta, `v0.5.0` ; la 1.0, `v1.0.0`.
  Ces deux derniers numéros sont une proposition, à confirmer le moment venu.
- Le numéro vit dans `Cargo.toml` (`[workspace.package] version`) et dans la chaîne
  `User-Agent` : les deux changent ensemble.

## Ce que contient une version

- Ses notes, tirées de la section correspondante de [CHANGELOG.md](../CHANGELOG.md), avec les
  chiffres de conformité du jour et les limites connues.
- Une archive `rutilium-<version>-windows-x86_64.zip` : l'exécutable, `LICENSE`, `README.md` et
  les licences des polices. L'exécutable n'est pas signé : les notes le disent.
- Le code source, que GitHub joint de lui-même.

## Marche à suivre

Pour la première préversion seulement : faire d'abord le ménage des branches noté à l'étape S
de la feuille de route.

1. Sur `main`, relancer les quatre vérifications et les suites de conformité touchées depuis
   la dernière version ; aucun taux ne recule.
2. Dans `CHANGELOG.md`, renommer « À venir » en `<version> — <date>` et rouvrir une section
   « À venir » vide. Mettre à jour la version dans `Cargo.toml`. Fusionner cette PR.
3. Poser l'étiquette sur le commit de fusion et la pousser :

   ```bash
   git tag -a v0.1.0-alpha.1 -m "Rutilium 0.1.0-alpha.1"
   git push origin v0.1.0-alpha.1
   ```

4. Le flux `.github/workflows/release.yml` construit l'exécutable sous Windows, compose
   l'archive et crée la release en **brouillon**, avec les notes du journal.
5. Essayer l'archive à la main sur une machine propre (lancement, une page, fermeture), puis
   publier le brouillon depuis l'onglet Releases.

Une version publiée ne se réécrit pas : une erreur se corrige par la version suivante.

## Ce qui viendra avec l'étape N

Installateur signé, mises à jour automatiques avec retour en arrière, canaux (nocturne, bêta,
stable), rapports de plantage. D'ici là, une préversion ne se met pas à jour seule.
