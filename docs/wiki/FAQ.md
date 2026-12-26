# FAQ

**Can I use it every day?**
Not yet. Part of the common sites does not render correctly, cookies do not survive a restart
and the sandbox is not finished.

**Is it derived from Chromium or Firefox?**
No. Rutilium follows Chromium's breakdown, but all the code is written in Rust, JavaScript
engine included. It relies on existing Rust libraries for text (Parley, HarfRust, ICU4X),
rasterization (Vello, wgpu) and TLS (rustls).

**Why "100% Rust"?**
So that no compiled C or C++ dependency enters the browser. The only exceptions are the
system APIs.

**Which systems does it run on?**
Windows only, for now.

**Will Chrome extensions work?**
No. The choice made is extensions in WebAssembly, with a native DOM API and capability-based
security. None of it ships yet.

**Where are the figures?**
In the repository: see [Conformance and measurements](Conformance-and-measurements).

**Under which license?**
3-clause BSD.
