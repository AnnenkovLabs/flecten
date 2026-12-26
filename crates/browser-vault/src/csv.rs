//! RFC 4180 with the quirks of browser exports: a BOM, CRLF and quoted line breaks.

pub(crate) fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut is_quoted = false;
    let end_row = |row: &mut Vec<String>, field: &mut String, rows: &mut Vec<Vec<String>>| {
        row.push(std::mem::take(field));
        let row = std::mem::take(row);
        if row.len() > 1 || !row[0].is_empty() {
            rows.push(row);
        }
    };
    let mut chars = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    while let Some(char) = chars.next() {
        match char {
            '"' if is_quoted => {
                if chars.next_if_eq(&'"').is_some() {
                    field.push('"');
                } else {
                    is_quoted = false;
                }
            }
            _ if is_quoted => field.push(char),
            '"' if field.is_empty() => is_quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\n' => end_row(&mut row, &mut field, &mut rows),
            '\r' if chars.peek() == Some(&'\n') => {}
            _ => field.push(char),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        end_row(&mut row, &mut field, &mut rows);
    }
    rows
}
