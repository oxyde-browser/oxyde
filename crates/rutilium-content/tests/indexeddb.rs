//! IndexedDB kept in the memory of the page.

use rutilium_content::Page;
use url::Url;

fn out(body: &str) -> String {
    let mut page = Page::from_html(
        Url::parse("https://exemple.test/").expect("url"),
        &format!(
            "<body><script>
             const seen = [];
             const show = () => document.body.setAttribute('data-out', seen.map(String).join(' '));
             const ask = (request) => new Promise((resolve, reject) => {{
               request.onsuccess = () => resolve(request.result);
               request.onerror = () => reject(request.error);
             }});
             const done = (tx) => new Promise((resolve, reject) => {{
               tx.oncomplete = () => resolve('complete');
               tx.onabort = () => reject(tx.error);
             }});
             (async () => {{ {body} }})().catch((e) => seen.push('threw ' + e.name + ': ' + e.message)).then(show);
             </script>"
        ),
    );
    page.run_scripts();
    for _ in 0..200 {
        let Some(due) = page.next_wake() else { break };
        page.tick(due);
    }
    let doc = page.document();
    let body = doc.find_html_element(doc.root(), "body").expect("body");
    doc.element(body)
        .and_then(|e| e.attr("data-out"))
        .unwrap_or("nothing was shown")
        .to_owned()
}

const OPEN: &str = "
    const open = indexedDB.open('shop', 2);
    open.onupgradeneeded = (event) => {
      seen.push('upgrade', event.oldVersion, event.newVersion);
      const db = open.result;
      const items = db.createObjectStore('items', { keyPath: 'id', autoIncrement: true });
      items.createIndex('by_kind', 'kind');
      items.createIndex('by_name', 'name', { unique: true });
      db.createObjectStore('notes');
    };
    const db = await ask(open);
";

#[test]
fn a_database_is_opened_filled_and_read() {
    assert_eq!(
        out(&format!(
            "{OPEN}
             seen.push(db.name, db.version, db.objectStoreNames.join(','), db.objectStoreNames.contains('notes'));
             const tx = db.transaction(['items', 'notes'], 'readwrite');
             const items = tx.objectStore('items');
             seen.push(await ask(items.add({{ name: 'pear', kind: 'fruit' }})));
             seen.push(await ask(items.add({{ name: 'leek', kind: 'vegetable' }})));
             seen.push(await ask(items.put({{ id: 7, name: 'plum', kind: 'fruit' }})));
             seen.push(await ask(items.add({{ name: 'kale', kind: 'vegetable' }})));
             await ask(tx.objectStore('notes').put('hello', 'greeting'));
             seen.push(await done(tx));
             const read = db.transaction('items').objectStore('items');
             seen.push(await ask(read.count()), (await ask(read.get(7))).name, await ask(read.get(99)));
             seen.push((await ask(read.getAll(IDBKeyRange.bound(2, 7)))).map((item) => item.name).join(','));
             seen.push((await ask(read.index('by_kind').getAll('fruit'))).map((item) => item.name).join(','));
             seen.push(await ask(read.index('by_kind').count('vegetable')), await ask(read.index('by_name').getKey('kale')));
             seen.push(await ask(db.transaction('notes').objectStore('notes').get('greeting')));
             seen.push((await indexedDB.databases()).map((d) => d.name + '@' + d.version).join(','));"
        )),
        "upgrade 0 2 shop 2 items,notes true 1 2 7 8 complete 4 plum undefined leek,plum pear,plum 2 8 hello shop@2"
    );
}

#[test]
fn cursors_walk_in_both_directions() {
    assert_eq!(
        out(&format!(
            "{OPEN}
             const tx = db.transaction('items', 'readwrite');
             const items = tx.objectStore('items');
             for (const [name, kind] of [['a', 'x'], ['b', 'y'], ['c', 'x'], ['d', 'y']]) items.add({{ name, kind }});
             const walk = (request, each) => new Promise((resolve) => {{
               request.onsuccess = () => {{
                 const cursor = request.result;
                 if (cursor === null) return resolve();
                 each(cursor);
               }};
             }});
             const names = [];
             await walk(items.openCursor(), (cursor) => {{ names.push(cursor.value.name + cursor.key); cursor.continue(); }});
             seen.push(names.join(''));
             names.length = 0;
             await walk(items.openCursor(IDBKeyRange.lowerBound(2), 'prev'), (cursor) => {{ names.push(cursor.value.name); cursor.advance(2); }});
             seen.push(names.join(''));
             names.length = 0;
             await walk(items.index('by_kind').openKeyCursor(null, 'nextunique'), (cursor) => {{ names.push(cursor.key + cursor.primaryKey); cursor.continue(); }});
             seen.push(names.join(''));
             await walk(items.openCursor(), (cursor) => {{
               if (cursor.value.kind === 'x') cursor.delete();
               else cursor.update({{ ...cursor.value, name: cursor.value.name.toUpperCase() }});
               cursor.continue();
             }});
             seen.push((await ask(items.getAll())).map((item) => item.name + item.id).join(''));
             seen.push(await done(tx));"
        )),
        "upgrade 0 2 a1b2c3d4 db x1y2 B2D4 complete"
    );
}

#[test]
fn a_broken_constraint_aborts_and_restores() {
    assert_eq!(
        out(&format!(
            "{OPEN}
             const first = db.transaction('items', 'readwrite');
             first.objectStore('items').add({{ name: 'pear', kind: 'fruit' }});
             await done(first);
             const tx = db.transaction('items', 'readwrite');
             const items = tx.objectStore('items');
             items.add({{ name: 'plum', kind: 'fruit' }});
             const twice = items.add({{ name: 'pear', kind: 'fruit' }});
             twice.onerror = () => seen.push('error', twice.error.name);
             await done(tx).catch((error) => seen.push('aborted', error.name));
             seen.push(await ask(db.transaction('items').objectStore('items').count()));
             // A handled error leaves the transaction alive.
             const kept = db.transaction('items', 'readwrite');
             const again = kept.objectStore('items').add({{ id: 1, name: 'fig', kind: 'fruit' }});
             again.onerror = (event) => {{ event.preventDefault(); seen.push('kept'); }};
             kept.objectStore('items').add({{ name: 'kiwi', kind: 'fruit' }});
             seen.push(await done(kept), await ask(db.transaction('items').objectStore('items').count()));
             try {{ db.transaction('nothing'); }} catch (e) {{ seen.push(e.name); }}
             try {{ db.createObjectStore('late'); }} catch (e) {{ seen.push(e.name); }}
             try {{ db.transaction('items').objectStore('items').put({{ name: 'x' }}); }} catch (e) {{ seen.push(e.name); }}
             try {{ db.transaction('notes', 'readwrite').objectStore('notes').put(1, {{}}); }} catch (e) {{ seen.push(e.name); }}"
        )),
        "upgrade 0 2 error ConstraintError aborted ConstraintError 1 kept complete 2 \
         NotFoundError InvalidStateError ReadOnlyError DataError"
    );
}

#[test]
fn versions_and_keys_follow_the_standard() {
    assert_eq!(
        out("
             const one = await ask(indexedDB.open('v'));
             seen.push(one.version);
             one.onversionchange = () => { seen.push('versionchange'); one.close(); };
             const open = indexedDB.open('v', 3);
             open.onupgradeneeded = (event) => seen.push('upgrade', event.oldVersion);
             const three = await ask(open);
             seen.push(three.version);
             await ask(indexedDB.open('v', 2)).catch((error) => seen.push(error.name));
             const gone = indexedDB.deleteDatabase('v');
             await ask(gone);
             seen.push((await indexedDB.databases()).length);
             seen.push(indexedDB.cmp(1, 'a'), indexedDB.cmp([1, 2], [1, 3]), indexedDB.cmp(new Date(5), 9),
               indexedDB.cmp('b', 'a'), indexedDB.cmp([], 'z'), indexedDB.cmp(new Uint8Array([1]).buffer, 'z'));
             try { indexedDB.cmp(NaN, 1); } catch (e) { seen.push(e.name); }
             try { IDBKeyRange.bound(2, 1); } catch (e) { seen.push(e.name); }
             seen.push(IDBKeyRange.bound('a', 'c', true).includes('a'), IDBKeyRange.only(4).includes(4),
               typeof indexedDB, indexedDB instanceof IDBFactory);
             try { new IDBFactory(); } catch (e) { seen.push(e.name); }"),
        "1 versionchange upgrade 1 3 VersionError 0 -1 -1 1 1 1 1 DataError DataError false true object true TypeError"
    );
}

#[test]
fn a_transaction_is_inactive_in_a_later_task() {
    assert_eq!(
        out(&format!(
            "{OPEN}
             const tx = db.transaction('items', 'readwrite');
             const store = tx.objectStore('items');
             const request = store.get(1);
             await new Promise((resolve) => {{
               request.onsuccess = () => {{
                 store.count();
                 Promise.resolve().then(() => {{ store.count(); seen.push('microtask'); }});
                 setTimeout(() => {{
                   try {{ store.count(); seen.push('wrong'); }} catch (e) {{ seen.push(e.name); }}
                   resolve();
                 }}, 0);
               }};
             }});"
        )),
        "upgrade 0 2 microtask TransactionInactiveError"
    );
}
