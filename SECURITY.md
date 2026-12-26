# Security

## Status

Rutilium is under development and **is not ready to read hostile content**: the sandbox is
not an `AppContainer`, the TLS cryptography provider is an unaudited pre-release, certificate
revocation is only checked for the server certificate (through its CRL, soft-failing,
intermediates not checked) and there are no automatic updates. These limitations are known and
tracked in step K of the [roadmap](docs/FEUILLE-DE-ROUTE.md): there is no need to report them.

Only the main branch receives fixes; published pre-releases are not patched afterwards.

## Reporting a vulnerability

Do not write it in a public issue. Use GitHub's private reporting: the **Security** tab of the
repository, then **Report a vulnerability**.

Give the version or the commit, the way to reproduce it (a minimal test page is ideal) and
what an attacker gains from it. Especially useful:

- an escape from the sandbox of a renderer process, or a bypass of site isolation;
- a page that reads a local file or the data of another site;
- a crash or an unbounded allocation caused by network input or by a message between processes;
- an invalid certificate being accepted.

The project has no bounty program.
