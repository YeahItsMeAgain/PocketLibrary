//! Portable-md5 link expansion and jacket URLs for LG+ search rows.
//!
//! A search page prints the `ads.php` link only for the mirror that answered.
//! The md5 is portable, so [`expand_libgen_mirrors`] rewrites that link into the
//! active failover order and the cover helpers derive a jacket URL from the same
//! row. This lives beside `parse` so the page parser and the link policy can
//! change separately, and every helper stays testable without a network.

use scraper::Selector;
use serde::{Deserialize, Serialize};

use super::mirror::Mirror;
use super::parse::normalize;

/// One mirror link attached to a search result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorLink {
    pub label: String,
    pub url: String,
}

/// A live LG+ result only prints the ads link for the host that answered. The
/// md5 is portable, so expand it to every active mirror in failover order and
/// let the download queue retry the file on each one.
///
/// Only a host in `active_mirrors` may be expanded: an unrecognised host keeps
/// the single link the page printed rather than inventing candidates. The list
/// is compiled bootstrap first, then discovered hosts, and is deduped by
/// [`host_label`] so an alias of a compiled host never adds a second link.
pub(crate) fn expand_libgen_mirrors(
    links: &mut Vec<MirrorLink>,
    base: &str,
    md5: &str,
    active_mirrors: &[Mirror],
) {
    let answering = host_label(base);
    if !active_mirrors
        .iter()
        .any(|mirror| host_label(&mirror.base).eq_ignore_ascii_case(&answering))
    {
        return;
    }
    let mut ordered: Vec<MirrorLink> = Vec::with_capacity(active_mirrors.len());
    for mirror in active_mirrors {
        let label = host_label(&mirror.base);
        if ordered
            .iter()
            .any(|link| link.label.eq_ignore_ascii_case(&label))
        {
            continue;
        }
        let link = links
            .iter()
            .find(|link| host_label(&link.url).eq_ignore_ascii_case(&label))
            .cloned()
            .unwrap_or_else(|| MirrorLink {
                label: label.clone(),
                url: format!("{}/ads.php?md5={md5}", mirror.base.trim_end_matches('/')),
            });
        ordered.push(link);
    }
    *links = ordered;
}

/// The cover directory for an LG+ topic badge.
///
/// `l` is the book collection, `f` fiction, `r` Russian fiction, `m` magazines
/// and `c` comics. Only `l`, `f` and `r` normally survive the app's format
/// filter, but `m`/`c` are mapped too so a stray PDF row still previews.
fn cover_prefix(topic: char) -> Option<&'static str> {
    match topic {
        'l' => Some("covers"),
        'f' => Some("fictioncovers"),
        'r' => Some("fictionruscovers"),
        'm' => Some("magzcovers"),
        'c' => Some("comiccovers"),
        _ => None,
    }
}

/// Derive the jacket URL from the topic badge in the title cell.
///
/// The badge is `<span class="badge badge-secondary">f 2848661</span>`, where
/// the letter is the topic and the number is the record id. Covers live at
/// `/<prefix>/<id rounded down to 1000>/<md5>.jpg` on every LG+ mirror. A row
/// without a recognised badge simply has no cover URL.
pub(crate) fn row_cover_url(
    cell: &scraper::ElementRef<'_>,
    badge_selector: &Selector,
    base: &str,
    md5: &str,
) -> Option<String> {
    let badge = cell.select(badge_selector).next()?;
    let text = normalize(&badge.text().collect::<String>());
    let mut parts = text.split_whitespace();
    let topic = parts.next()?.chars().next()?.to_ascii_lowercase();
    let id = parts.next()?.parse::<u64>().ok()?;
    let prefix = cover_prefix(topic)?;
    let folder = (id / 1000) * 1000;
    Some(format!(
        "{}/{}/{}/{}.jpg",
        base.trim_end_matches('/'),
        prefix,
        folder,
        md5
    ))
}

/// Read the mirror's own cover reference from the leading `covers=on` cell.
///
/// The table points at the thumbnail (`<md5>_small.jpg`); strip the suffix so
/// `cover_url` names the jacket and the preview command can ask for either
/// size.
pub(crate) fn inline_cover_url(
    cell: &scraper::ElementRef<'_>,
    image_selector: &Selector,
    base: &str,
) -> Option<String> {
    let src = cell.select(image_selector).next()?.value().attr("src")?;
    let src = src.trim();
    if src.is_empty() {
        return None;
    }
    let url = absolute(base, src);
    Some(match url.strip_suffix("_small.jpg") {
        Some(prefix) => format!("{prefix}.jpg"),
        None => url,
    })
}

pub(crate) fn absolute(base: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        href.to_owned()
    } else {
        format!(
            "{}/{}",
            base.trim_end_matches('/'),
            href.trim_start_matches('/')
        )
    }
}

pub(crate) fn host_label(url: &str) -> String {
    let without_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(without_scheme)
        .trim_start_matches("www.")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::super::mirror::BOOTSTRAP_MIRRORS;
    use super::super::parse::{ParseOutcome, parse_search_page};
    use super::*;

    fn compiled_mirrors() -> Vec<Mirror> {
        BOOTSTRAP_MIRRORS
            .iter()
            .map(|base| Mirror::new(*base))
            .collect()
    }

    #[test]
    fn derives_a_cover_url_from_the_topic_badge() {
        let body = include_str!("../../tests/fixtures/libgen-rock-paper-scissors.html");
        let ParseOutcome::Page(page) = parse_search_page(body, "https://libgen.li", &[]) else {
            panic!("expected a search page");
        };
        let flatiron = page
            .results
            .iter()
            .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
            .expect("the Flatiron EPUB");
        assert_eq!(
            flatiron.cover_url.as_deref(),
            Some("https://libgen.li/fictioncovers/3913000/a1423442916f2f3def9517a3bf4dee48.jpg")
        );
        let json = serde_json::to_value(flatiron).expect("serialise result");
        assert_eq!(
            json["coverUrl"],
            "https://libgen.li/fictioncovers/3913000/a1423442916f2f3def9517a3bf4dee48.jpg"
        );
    }

    #[test]
    fn rows_without_a_usable_badge_have_no_cover_url() {
        let body = format!(
            r#"<html><body><table id="tablelibgen"><tbody>
            <tr>
              <td>The Book Without A Badge</td><td>Ada Author</td><td>Brass &amp; Co.</td>
              <td>2021</td><td>English</td><td>200</td>
              <td><a href="/file.php?id=1">3 MB</a></td><td>epub</td>
              <td><a href="/ads.php?md5={no_badge}">1</a></td>
            </tr>
            <tr>
              <td>The Article <span class="badge badge-secondary">a 1999</span></td>
              <td>Ada Author</td><td>Brass &amp; Co.</td><td>2021</td><td>English</td>
              <td>200</td><td><a href="/file.php?id=2">3 MB</a></td><td>epub</td>
              <td><a href="/ads.php?md5={article}">1</a></td>
            </tr>
            <tr>
              <td>Русская проза <span class="badge badge-secondary">r 528073</span></td>
              <td>Автор</td><td>Издательство</td><td>2021</td><td>Russian</td>
              <td>200</td><td><a href="/file.php?id=3">3 MB</a></td><td>pdf</td>
              <td><a href="/ads.php?md5={russian}">1</a></td>
            </tr>
            </tbody></table></body></html>"#,
            no_badge = "0".repeat(32),
            article = "1".repeat(32),
            russian = "2".repeat(32),
        );
        let ParseOutcome::Page(page) = parse_search_page(&body, "https://libgen.bz", &[]) else {
            panic!("expected a search page");
        };
        assert_eq!(page.results.len(), 3);
        assert_eq!(page.results[0].cover_url, None);
        assert_eq!(page.results[1].cover_url, None);
        assert_eq!(
            page.results[2].cover_url.as_deref(),
            Some("https://libgen.bz/fictionruscovers/528000/22222222222222222222222222222222.jpg")
        );
    }

    #[test]
    fn a_search_from_a_compiled_host_expands_across_the_compiled_order() {
        let body = include_str!("../../tests/fixtures/libgen-rock-paper-scissors.html");
        let ParseOutcome::Page(page) =
            parse_search_page(body, "https://libgen.li", &compiled_mirrors())
        else {
            panic!("expected a search page");
        };
        let result = page
            .results
            .iter()
            .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
            .expect("the Flatiron EPUB");
        assert_eq!(result.mirrors.len(), 5);
        let hosts: Vec<&str> = result
            .mirrors
            .iter()
            .map(|mirror| mirror.label.as_str())
            .collect();
        assert_eq!(
            hosts,
            vec![
                "libgen.li",
                "libgen.bz",
                "libgen.vg",
                "libgen.la",
                "libgen.gl"
            ]
        );
        assert!(result.mirrors.iter().all(|mirror| {
            mirror
                .url
                .contains("ads.php?md5=a1423442916f2f3def9517a3bf4dee48")
        }));
    }

    #[test]
    fn a_search_from_a_discovered_only_host_expands_across_compiled_then_discovered() {
        let body = include_str!("../../tests/fixtures/libgen-rock-paper-scissors.html");
        let mut mirrors = compiled_mirrors();
        mirrors.push(Mirror::new("https://libgen.example"));
        let ParseOutcome::Page(page) = parse_search_page(body, "https://libgen.example", &mirrors)
        else {
            panic!("expected a search page");
        };
        let result = page
            .results
            .iter()
            .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
            .expect("the Flatiron EPUB");
        let hosts: Vec<&str> = result
            .mirrors
            .iter()
            .map(|mirror| mirror.label.as_str())
            .collect();
        assert_eq!(
            hosts,
            vec![
                "libgen.li",
                "libgen.bz",
                "libgen.vg",
                "libgen.la",
                "libgen.gl",
                "libgen.example"
            ],
            "the compiled fallback order comes first, the discovered host after it"
        );
        let discovered = result
            .mirrors
            .iter()
            .find(|mirror| mirror.label == "libgen.example")
            .expect("the answering discovered host keeps its link");
        assert_eq!(
            discovered.url,
            "https://libgen.example/ads.php?md5=a1423442916f2f3def9517a3bf4dee48"
        );
    }

    #[test]
    fn an_unknown_host_never_invents_links() {
        let body = include_str!("../../tests/fixtures/libgen-rock-paper-scissors.html");
        let ParseOutcome::Page(page) =
            parse_search_page(body, "https://libgen.mystery", &compiled_mirrors())
        else {
            panic!("expected a search page");
        };
        let result = page
            .results
            .iter()
            .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
            .expect("the Flatiron EPUB");
        assert_eq!(
            result.mirrors.len(),
            1,
            "a host outside the active list must not be expanded"
        );
        assert_eq!(result.mirrors[0].label, "libgen.mystery");
        assert_eq!(
            result.mirrors[0].url,
            "https://libgen.mystery/ads.php?md5=a1423442916f2f3def9517a3bf4dee48"
        );
    }

    #[test]
    fn a_discovered_host_that_duplicates_a_compiled_one_adds_no_second_link() {
        let body = include_str!("../../tests/fixtures/libgen-rock-paper-scissors.html");
        let mut mirrors = compiled_mirrors();
        // Both are the same host_label as the compiled libgen.li.
        mirrors.push(Mirror::new("https://libgen.li/"));
        mirrors.push(Mirror::new("https://www.libgen.li"));
        let ParseOutcome::Page(page) = parse_search_page(body, "https://libgen.li", &mirrors)
        else {
            panic!("expected a search page");
        };
        let result = page
            .results
            .iter()
            .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
            .expect("the Flatiron EPUB");
        let hosts: Vec<&str> = result
            .mirrors
            .iter()
            .map(|mirror| mirror.label.as_str())
            .collect();
        assert_eq!(
            hosts,
            vec![
                "libgen.li",
                "libgen.bz",
                "libgen.vg",
                "libgen.la",
                "libgen.gl"
            ],
            "a discovered alias must not add a second link for the same host"
        );
    }
}
