use fl_tools_web::{html_to_markdown, parse_search_results};

fn markdown(html: &str) -> String {
    html_to_markdown(html, Some("https://example.com/docs")).markdown
}

#[test]
fn keeps_content_and_drops_chrome() {
    let page = html_to_markdown(
        "<html><head><title>Docs &amp; API</title></head><body><nav>Menu</nav><main><h1>Guide</h1>\
         <p>Read <a href=\"/api\">API</a></p><pre><code>const x = 1;</code></pre></main>\
         <footer>Bye</footer></body></html>",
        Some("https://example.com/docs"),
    );
    assert_eq!(page.title, "Docs & API");
    assert_eq!(
        page.markdown,
        "# Guide\n\nRead [API](https://example.com/api)\n\n```\nconst x = 1;\n```"
    );
}

#[test]
fn keeps_spaces_around_inline_elements() {
    assert_eq!(
        markdown("<p>use <code>x</code> and <b>y</b></p>"),
        "use `x` and y"
    );
    assert_eq!(
        markdown("<a href=/a><b>Hello</b> <i>wor</i>ld <code>f()</code></a>"),
        "[Hello world `f()`](https://example.com/a)"
    );
}

#[test]
fn writes_tables_with_links_and_omitted_end_tags() {
    assert_eq!(
        markdown("<table><tr><th>a|b<th><p><a href=/x>x</a></p></tr><tr><td>1<td>2</table>end"),
        "| a\\|b | [x](https://example.com/x) |\n| 1 | 2 |\n\nend"
    );
}

#[test]
fn loses_no_text_to_stray_markup() {
    assert_eq!(
        markdown("<p>1 < 2 &constructor; &#x41;</p>"),
        "1 < 2 &constructor; A"
    );
    assert_eq!(
        markdown("<a href=/a>never closed"),
        "[never closed](https://example.com/a)"
    );
    // Lower-casing this letter changes its length, which must not move positions.
    let page = html_to_markdown(
        "\u{130}\u{130}<title>T</title><script>bad()</script>ok",
        None,
    );
    assert_eq!(
        (page.title.as_str(), page.markdown.as_str()),
        ("T", "\u{130}\u{130} ok")
    );
}

#[test]
fn reads_duckduckgo_results() {
    let results = parse_search_results(
        "<a class=\"x result__a\" href=\"//duckduckgo.com/l/?uddg=https%3A%2F%2Fa.dev%2Fp&amp;rut=1\">\
         <b>One</b> hit</a><a class=\"result__snippet\">The &lt;first&gt;</a>\
         <a class=\"result__a\" href=\"https://b.dev\">Two</a>",
        8,
    );
    let found: Vec<_> = results
        .iter()
        .map(|r| (r.title.as_str(), r.url.as_str(), r.snippet.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("One hit", "https://a.dev/p", "The <first>"),
            ("Two", "https://b.dev", "")
        ]
    );
}
