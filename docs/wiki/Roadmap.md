# Roadmap

The reference task list is `docs/FEUILLE-DE-ROUTE.md` in the repository; this page only gives
its outline.

The goal is that a person can make Rutilium their daily browser on Windows. Three milestones,
to be reached in order:

| Milestone | What it allows | Steps |
|---|---|---|
| **Alpha** | reading and using common sites | H (everyday sites load), I (the page is faithful), J (nothing gets lost) |
| **Beta** | using it every day, handing it to testers | K (it can be trusted), M (the rest of the browser), N (it can be distributed) |
| **1.0** | recommending it, with figures to back it up | O (media), P (extended platform, including WebAssembly extensions), L (speed), Q (other systems), R (public benchmarks) |

Step L (speed) belongs to the beta milestone but is done after step P: first that nothing is
missing any more, then speed. Step S (the repository, the wiki, the releases, the project
page) moves forward continuously.

Today steps H and I are in progress; alpha has not been reached.

Windows is the only target for now. Step Q then brings macOS, Linux and a mobile version,
whose first target is [Rustine OS](https://github.com/Mister6mik/rustine), followed by
Android, iOS and iPadOS.

Each step has a measurable exit criterion, for example "40 readable home pages out of the 50
reference sites" for step H.
