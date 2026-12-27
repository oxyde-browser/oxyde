//! Manual trial of a frame of another site, in the real window.
//!
//! ```text
//! cargo build --release -p rutilium
//! cargo run --release -p rutilium --example two_sites
//! ```
//!
//! Serves a page on `http://127.0.0.1:PORT/` that embeds a frame from
//! `http://localhost:PORT/`: the same local server under two names, which
//! are two sites for the browser, so nothing has to be added to the hosts
//! file. Then opens the page in the browser built next to this example,
//! and stops when its window is closed. The page lists what to try with
//! the mouse and the keyboard. With `-- --serve-only`, only serves the
//! page and prints its address.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;

/// Port tried first; any free one otherwise.
const PORT: u16 = 8765;

const TOP: &str = r"<!doctype html>
<meta charset=utf-8>
<title>Frame of another site: manual trial</title>
<body style='font: 15px sans-serif; margin: 16px'>
<h1 style='font-size: 20px'>Frame of another site: manual trial</h1>
<p>This page is on <b>127.0.0.1</b>. The green box below is a frame on <b>localhost</b>,
another site, drawn by a process of its own.</p>
<ol>
<li>Click the button in the frame: its counter goes up, and the line under the frame says so.</li>
<li>Click the field in the frame and type: the text appears in the frame, not in the field of the page.</li>
<li>Click the field of the page and type: the text appears in the page, not in the frame.</li>
<li>Turn the wheel over the frame: the frame scrolls; at its end, the page scrolls.</li>
<li>Scroll the frame down and click its link: the frame shows a second document, the page stays.</li>
<li>Press <i>Show a box over the frame</i>, then click the field in the grey box and type: the text
appears in the grey box.</li>
</ol>
<p>Field of the page: <input id=mine size=30> <button id=show>Show a box over the frame</button></p>
<div style='position: relative; width: 420px'>
<iframe src='http://localhost:PORT/frame' style='width: 400px; height: 220px; border: 2px solid #333'></iframe>
<div id=over style='display: none; position: absolute; left: 60px; top: 40px; width: 240px; height: 90px;
  background: #ddd; border: 1px solid #333; padding: 10px'>A box of the page.<br><input id=boxed size=20></div>
</div>
<p id=said style='color: #060'>The frame has said nothing yet.</p>
<div style='height: 900px; border-left: 4px dotted #999; padding-left: 8px'>Room for the page to scroll.</div>
<script>
addEventListener('message', function (event) {
  document.getElementById('said').textContent =
    'The frame (' + event.origin + ') says: ' + event.data;
});
document.getElementById('show').addEventListener('click', function () {
  var over = document.getElementById('over');
  over.style.display = over.style.display === 'none' ? 'block' : 'none';
});
</script>
";

const FRAME: &str = r"<!doctype html>
<meta charset=utf-8>
<body style='font: 15px sans-serif; margin: 12px; background: #cfc'>
<p><button id=count>Clicked 0 times</button></p>
<p>Field of the frame: <input id=field size=20></p>
<p id=typed>Nothing typed yet.</p>
<div style='height: 500px; border-left: 4px dotted #393; padding-left: 8px'>Room for the frame to scroll.</div>
<p><a href='/second'>A link to a second document of the frame</a></p>
<script>
var clicks = 0;
document.getElementById('count').addEventListener('click', function () {
  clicks += 1;
  this.textContent = 'Clicked ' + clicks + ' times';
  parent.postMessage('button clicked ' + clicks + ' times', '*');
});
document.getElementById('field').addEventListener('input', function () {
  document.getElementById('typed').textContent = 'Typed in the frame: ' + this.value;
});
addEventListener('scroll', function () {
  parent.postMessage('scrolled to ' + Math.round(scrollY), '*');
});
</script>
";

const SECOND: &str = r"<!doctype html>
<meta charset=utf-8>
<body style='font: 15px sans-serif; margin: 12px; background: #cdf'>
<p>Second document of the frame.</p>
<p><a href='/frame'>Back to the first</a></p>
<script>parent.postMessage('second document shown', '*');</script>
";

/// Answers one request: the page under the first name, the documents of
/// the frame under the second.
fn answer(stream: TcpStream, port: u16) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut host = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("host")
        {
            value.trim().clone_into(&mut host);
        }
    }
    let path = first.split_whitespace().nth(1).unwrap_or("/");
    let framed = host.starts_with("localhost");
    let body = match (framed, path) {
        (false, "/") => Some(TOP.replace("PORT", &port.to_string())),
        (true, "/frame") => Some(FRAME.to_owned()),
        (true, "/second") => Some(SECOND.to_owned()),
        _ => None,
    };
    let mut stream = stream;
    match body {
        Some(body) => write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
             Cache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ),
        None => write!(
            stream,
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ),
    }
}

/// Serves `listener` on a thread of its own.
fn serve(listener: TcpListener, port: u16) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                // A connection cut by the browser is not worth a word.
                let _ = answer(stream, port);
            });
        }
    });
}

fn main() -> std::io::Result<()> {
    let listener =
        TcpListener::bind(("127.0.0.1", PORT)).or_else(|_| TcpListener::bind(("127.0.0.1", 0)))?;
    let port = listener.local_addr()?.port();
    // `localhost` may be looked up as `::1` first: the same server there.
    if let Ok(v6) = TcpListener::bind(("::1", port)) {
        serve(v6, port);
    }
    serve(listener, port);
    let address = format!("http://127.0.0.1:{port}/");
    // The browser is built next to the examples directory.
    let browser = std::env::current_exe()?
        .parent()
        .and_then(std::path::Path::parent)
        .map(|dir| dir.join(format!("rutilium{}", std::env::consts::EXE_SUFFIX)));
    let serve_only = std::env::args().any(|arg| arg == "--serve-only");
    match browser.filter(|path| !serve_only && path.exists()) {
        Some(browser) => {
            println!("Opening {address} in {}", browser.display());
            let status = Command::new(browser)
                .arg("--no-profile")
                .arg(&address)
                .status()?;
            println!("The browser has stopped ({status}).");
        }
        None => {
            if !serve_only {
                println!(
                    "The browser is not built: run `cargo build --release -p rutilium` first."
                );
            }
            println!("Open {address} in the browser. Ctrl+C stops this server.");
            loop {
                std::thread::park();
            }
        }
    }
    Ok(())
}
