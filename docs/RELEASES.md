# Publishing a version

## Numbers

- Until the alpha milestone of the [roadmap](FEUILLE-DE-ROUTE.md) is reached: pre-releases
  `v0.1.0-alpha.N`, published as "pre-release" on GitHub.
- Reaching the alpha milestone gives `v0.1.0`; the beta milestone, `v0.5.0`; 1.0, `v1.0.0`.
  The last two numbers are a proposal, to be confirmed when the time comes.
- The number lives in `Cargo.toml` (`[workspace.package] version`) and in the `User-Agent`
  string: the two change together.

## What a version contains

- Its notes, taken from the corresponding section of [CHANGELOG.md](../CHANGELOG.md), with
  the conformance figures of the day and the known limitations.
- An archive `rutilium-<version>-windows-x86_64.zip`: the executable, `LICENSE`, `README.md`
  and the font licenses. The executable is not signed: the notes say so.
- The source code, which GitHub attaches by itself.

## Steps

For the first pre-release only: first do the branch clean-up recorded in step S of the
roadmap.

1. On `main`, re-run the four checks and the conformance suites touched since the last
   version; no rate goes down.
2. In `CHANGELOG.md`, rename "Unreleased" to `<version> — <date>` and open a new, empty
   "Unreleased" section. Update the version in `Cargo.toml`. Merge this PR.
3. Put the tag on the merge commit and push it:

   ```bash
   git tag -a v0.1.0-alpha.1 -m "Rutilium 0.1.0-alpha.1"
   git push origin v0.1.0-alpha.1
   ```

4. The `.github/workflows/release.yml` workflow builds the executable on Windows, assembles
   the archive and creates the release as a **draft**, with the notes from the changelog.
5. Try the archive by hand on a clean machine (launch, one page, exit), then publish the
   draft from the Releases tab.

A published version is not rewritten: a mistake is fixed by the next version.

## What will come with step N

Signed installer, automatic updates with rollback, channels (nightly, beta, stable), crash
reports. Until then, a pre-release does not update itself.
