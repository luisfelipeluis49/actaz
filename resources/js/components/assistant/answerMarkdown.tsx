/**
 * Minimal Markdown parser for assistant answers (#418).
 * Produces plain data structures so AnswerText builds React elements and never interprets raw HTML.
 */

export type AnswerBlock =
    | { kind: 'heading'; level: 'h4' | 'h5'; text: string }
    | { kind: 'ul'; items: string[] }
    | { kind: 'ol'; items: string[] }
    | { kind: 'paragraph'; text: string };

const HEADING = /^(#{1,6})\s+(.+)$/;
const BULLET = /^\s*[-*]\s+(.+)$/;
const ORDERED = /^\s*\d+\.\s+(.+)$/;

function flushParagraph(blocks: AnswerBlock[], lines: string[]) {
    if (lines.length === 0) return;
    blocks.push({ kind: 'paragraph', text: lines.join('\n') });
    lines.length = 0;
}

function pushListItem(blocks: AnswerBlock[], kind: 'ul' | 'ol', item: string) {
    const last = blocks.at(-1);
    if (last?.kind === kind) {
        last.items.push(item);
        return;
    }
    blocks.push({ kind, items: [item] });
}

/** Splits an answer into headings, bullet/numbered lists and paragraphs. */
export function parseAnswerBlocks(answer: string): AnswerBlock[] {
    const blocks: AnswerBlock[] = [];
    const paragraph: string[] = [];
    for (const raw of answer.replace(/\r\n?/g, '\n').split('\n')) {
        const trimmed = raw.trim();
        if (trimmed === '') {
            flushParagraph(blocks, paragraph);
            continue;
        }
        const heading = HEADING.exec(trimmed);
        if (heading) {
            flushParagraph(blocks, paragraph);
            blocks.push({ kind: 'heading', level: heading[1].length <= 2 ? 'h4' : 'h5', text: heading[2].trim() });
            continue;
        }
        const bullet = BULLET.exec(raw);
        if (bullet) {
            flushParagraph(blocks, paragraph);
            pushListItem(blocks, 'ul', bullet[1].trim());
            continue;
        }
        const ordered = ORDERED.exec(raw);
        if (ordered) {
            flushParagraph(blocks, paragraph);
            pushListItem(blocks, 'ol', ordered[1].trim());
            continue;
        }
        paragraph.push(raw);
    }
    flushParagraph(blocks, paragraph);
    return blocks;
}

const ACCENT_MAP: Record<string, string> = {
    cláusula: 'clausula',
    audiência: 'audiencia',
    perícia: 'pericia',
    título: 'titulo',
    publicação: 'publicacao',
    memória: 'memoria',
};

/** Normalizes `[título: 7]` to `titulo:7` so it matches the server's canonical `ref_key`. */
export function normalizeMarker(token: string): string {
    const inner = token.slice(1, -1).trim();
    const colon = inner.indexOf(':');
    if (colon < 0) return inner;
    const rawPrefix = inner.slice(0, colon).trim().toLowerCase();
    const prefix = ACCENT_MAP[rawPrefix] ?? rawPrefix;
    const id = inner.slice(colon + 1).trim();
    return `${prefix}:${id}`;
}
