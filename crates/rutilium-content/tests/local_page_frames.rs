//! Frames of a page read from a local file. In a program of its own: the
//! filter of frames is that of the whole process.

use rutilium_content::Page;
use url::Url;

const SILENT: &str = "https://login.exemple.test/silent";

#[test]
fn a_frame_from_the_network_does_not_open_a_local_file() {
    rutilium_content::set_frame_filter(|_, _| true);
    let local = Url::parse("file:///home/page.html").expect("url");
    let mut page = Page::from_html(local, &format!("<body><iframe src='{SILENT}'></iframe>"));
    let silent = Url::parse(SILENT).expect("url");
    assert_eq!(page.pending_frames(), vec![silent.clone()]);
    let leaves = "<body><script>location.href = 'file:///home/secret.html'</script>";
    page.set_frame(&silent, Some(leaves));
    page.run_scripts();
    page.load_ready_frames();
    assert_eq!(page.pending_frames(), Vec::new());
    assert_eq!(page.take_navigations(), Vec::new());
}
