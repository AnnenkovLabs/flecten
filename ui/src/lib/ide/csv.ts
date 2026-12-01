export interface ParsedDelimitedTable {
  headers: string[];
  rows: string[][];
  truncated: boolean;
  delimiter: "," | "\t" | ";";
}

const MAX_DISPLAY_ROWS = 2000;

function detectDelimiter(text: string, path: string): "," | "\t" | ";" {
  if (path.toLowerCase().endsWith(".tsv")) return "\t";
  const firstLineEnd = text.indexOf("\n");
  const firstLine = firstLineEnd >= 0 ? text.slice(0, firstLineEnd) : text;
  let commas = 0;
  let tabs = 0;
  let semicolons = 0;
  let inQuotes = false;
  for (let index = 0; index < firstLine.length; index += 1) {
    const ch = firstLine[index];
    if (ch === '"') inQuotes = !inQuotes;
    else if (!inQuotes) {
      if (ch === ",") commas += 1;
      else if (ch === "\t") tabs += 1;
      else if (ch === ";") semicolons += 1;
    }
  }
  if (tabs > commas && tabs >= semicolons) return "\t";
  if (semicolons > commas && semicolons > tabs) return ";";
  return ",";
}

/** RFC 4180 parser supporting quoted fields, escaped quotes, and embedded newlines. */
export function parseDelimitedText(
  text: string,
  path: string,
  maxRows = MAX_DISPLAY_ROWS,
): ParsedDelimitedTable {
  const delimiter = detectDelimiter(text, path);
  const allRows: string[][] = [];
  let currentRow: string[] = [];
  let field = "";
  let inQuotes = false;
  let truncated = false;

  for (let index = 0; index < text.length; index += 1) {
    const ch = text[index] ?? "";
    if (inQuotes) {
      if (ch === '"') {
        if (text[index + 1] === '"') {
          field += '"';
          index += 1;
        } else {
          inQuotes = false;
        }
      } else {
        field += ch;
      }
      continue;
    }
    if (ch === '"' && field.length === 0) {
      inQuotes = true;
    } else if (ch === delimiter) {
      currentRow.push(field);
      field = "";
    } else if (ch === "\r" || ch === "\n") {
      if (ch === "\r" && text[index + 1] === "\n") index += 1;
      currentRow.push(field);
      field = "";
      if (currentRow.length > 1 || (currentRow[0] ?? "").length > 0) {
        allRows.push(currentRow);
        if (allRows.length > maxRows) {
          truncated = true;
          break;
        }
      }
      currentRow = [];
    } else {
      field += ch;
    }
  }

  if (!truncated && (field.length > 0 || currentRow.length > 0)) {
    currentRow.push(field);
    if (currentRow.length > 1 || (currentRow[0] ?? "").length > 0) {
      allRows.push(currentRow);
    }
  }

  if (allRows.length === 0) {
    return { headers: [], rows: [], truncated: false, delimiter };
  }
  const headerRow = allRows[0] ?? [];
  const dataRows = allRows.slice(1);
  const width = Math.max(headerRow.length, ...dataRows.map((row) => row.length));
  const headers = Array.from({ length: width }, (_, index) => {
    const label = headerRow[index]?.trim() ?? "";
    return label || `Column ${index + 1}`;
  });
  const rows = dataRows.map((row) => Array.from({ length: width }, (_, index) => row[index] ?? ""));
  return { headers, rows, truncated, delimiter };
}
