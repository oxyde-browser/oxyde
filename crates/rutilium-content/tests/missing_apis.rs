//! Interfaces that real sites read at start-up and that were not defined.

use rutilium_content::Page;
use url::Url;

fn out(html: &str) -> String {
    let mut page = Page::from_html(Url::parse("https://exemple.test/").expect("url"), html);
    page.run_scripts();
    let doc = page.document();
    let body = doc.find_html_element(doc.root(), "body").expect("body");
    doc.element(body)
        .and_then(|e| e.attr("data-out"))
        .unwrap_or_default()
        .to_owned()
}

fn script(body: &str) -> String {
    out(&format!(
        "<body><video id=v src=/a.mp4></video><audio id=a></audio><data id=d value=7></data>\
         <progress id=p value=2 max=8></progress><meter id=m value=3 max=4></meter>\
         <source id=s src=/b.webm type=video/webm>\
         <script>const seen = [];\ntry {{ {body} }} catch (e) {{ seen.push('threw ' + e); }}\n\
         document.body.setAttribute('data-out', seen.map(String).join(' '));</script>"
    ))
}

#[test]
fn performance_navigation_describes_a_plain_load() {
    assert_eq!(
        script(
            "seen.push(performance.navigation.type, performance.navigation.redirectCount,
               performance.navigation instanceof PerformanceNavigation,
               PerformanceNavigation.TYPE_RELOAD, performance.navigation.TYPE_BACK_FORWARD);"
        ),
        "0 0 true 1 2"
    );
}

#[test]
fn media_elements_share_html_media_element() {
    assert_eq!(
        script(
            "const v = document.getElementById('v'), a = document.getElementById('a');
             seen.push(v instanceof HTMLMediaElement, a instanceof HTMLMediaElement,
               v instanceof HTMLVideoElement, a instanceof HTMLVideoElement,
               Object.getPrototypeOf(HTMLVideoElement) === HTMLMediaElement,
               v instanceof HTMLElement, document.body instanceof HTMLMediaElement,
               v.paused, v.ended, v.error, v.networkState, v.readyState, v.volume, v.playbackRate,
               HTMLMediaElement.HAVE_ENOUGH_DATA, v.NETWORK_NO_SOURCE, v.videoWidth,
               v.src, typeof v.play, typeof v.textTracks, MediaError.MEDIA_ERR_DECODE);
             v.volume = 0.5; v.playbackRate = 2;
             seen.push(v.volume, v.playbackRate, a.volume);
             try { v.volume = 3; } catch (e) { seen.push(e.name); }
             const play = HTMLMediaElement.prototype.play;
             seen.push(typeof play, 'paused' in HTMLMediaElement.prototype);"
        ),
        "true true true false true true false true false null 0 0 1 1 4 3 0 \
         https://exemple.test/a.mp4 function object 3 0.5 2 1 IndexSizeError function true"
    );
}

#[test]
fn small_element_interfaces_exist() {
    assert_eq!(
        script(
            "const d = document.getElementById('d'), p = document.getElementById('p'),
               m = document.getElementById('m'), s = document.getElementById('s');
             seen.push(d instanceof HTMLDataElement, d.value, p instanceof HTMLProgressElement,
               p.value, p.max, p.position, m instanceof HTMLMeterElement, m.value, m.max, m.optimum,
               s instanceof HTMLSourceElement, s.src, s.type,
               document.createElement('output') instanceof HTMLOutputElement,
               document.createElement('object') instanceof HTMLObjectElement,
               document.createElement('embed') instanceof HTMLEmbedElement,
               document.createElement('track') instanceof HTMLTrackElement,
               document.createElement('col') instanceof HTMLTableColElement,
               document.createElement('del') instanceof HTMLModElement,
               document.createElement('datalist') instanceof HTMLDataListElement,
               document.createElement('progress').position);
             d.value = 'x'; seen.push(d.getAttribute('value'));
             seen.push(typeof p.value, typeof m.value, typeof p.max);
             p.value = 4; m.value = '1.5'; seen.push(p.value + 1, m.value + 1, p.getAttribute('value'));
             const o = document.createElement('output'); o.value = 'sum'; seen.push(o.textContent, o.value);
             try { HTMLMediaElement.prototype.volume; } catch (e) { seen.push(e.name); }
             try { HTMLMediaElement.prototype.volume = 1; } catch (e) { seen.push(e.name); }"
        ),
        "true 7 true 2 8 0.25 true 3 4 0.5 true https://exemple.test/b.webm video/webm \
         true true true true true true true -1 x number number number 5 2.5 4 sum sum TypeError TypeError"
    );
}

#[test]
fn dom_matrix_composes_and_inverts() {
    assert_eq!(
        script(
            "const m = new DOMMatrix();
             seen.push(m.isIdentity, m.is2D, String(m));
             const t = m.translate(10, 20).scale(2);
             seen.push(String(t), m.isIdentity, t.e, t.m41, t.a);
             const p = t.transformPoint({ x: 1, y: 1 });
             seen.push(p.x, p.y, p instanceof DOMPoint);
             const back = t.inverse().transformPoint(p);
             seen.push(back.x, back.y);
             const r = new DOMMatrix().rotate(90).transformPoint(new DOMPoint(1, 0));
             seen.push(Math.round(r.x * 1e6) / 1e6, Math.round(r.y * 1e6) / 1e6);
             seen.push(String(new DOMMatrix('translate(5px, 6px) scale(3)')));
             seen.push(String(new DOMMatrix('matrix(1, 2, 3, 4, 5, 6)').multiply(new DOMMatrix([1, 0, 0, 1, 1, 1]))));
             seen.push(new DOMMatrix('none').isIdentity, new DOMMatrix([1,0,0,0,0,1,0,0,0,0,1,0,0,0,7,1]).is2D);
             seen.push(new DOMMatrixReadOnly([2, 0, 0, 2, 0, 0]).a, 'multiplySelf' in DOMMatrixReadOnly.prototype);
             m.a = 4; m.m42 = 9; seen.push(String(m));
             seen.push(Number.isNaN(new DOMMatrix([0, 0, 0, 0, 0, 0]).inverse().a));
             seen.push(DOMMatrix.fromMatrix({ a: 2, f: 3 }).toString(), WebKitCSSMatrix === DOMMatrix);
             seen.push(new DOMPoint(1, 2).matrixTransform(new DOMMatrix().translate(1, 1)).y);
             try { new DOMMatrix('rotate(1em)'); } catch (e) { seen.push(e.name); }
             seen.push(JSON.stringify(new DOMPoint(1, 2, 3)));"
        ),
        "true true matrix(1, 0, 0, 1, 0, 0) matrix(2, 0, 0, 2, 10, 20) true 10 10 2 12 22 true 1 1 \
         0 1 matrix(3, 0, 0, 3, 5, 6) matrix(1, 2, 3, 4, 9, 12) true false 2 false \
         matrix(4, 0, 0, 1, 0, 9) true matrix(2, 0, 0, 1, 0, 3) true 3 SyntaxError \
         {\"x\":1,\"y\":2,\"z\":3,\"w\":1}"
    );
}
