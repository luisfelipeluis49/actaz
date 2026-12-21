/** Content model of the blog (#389). Posts are data files in `posts/`, rendered by `PostBody`. */
export type PostBlock =
    | { kind: 'p'; text: string }
    | { kind: 'h2'; id: string; text: string }
    /** Literal quote of a statute or rule, with its source. */
    | { kind: 'law'; source: string; text: string }
    /** Numbered points: a bold lead-in and one sentence. */
    | { kind: 'points'; items: { t: string; d: string }[] }
    | { kind: 'pull'; text: string };

export type PostCover =
    | { kind: 'art219' }
    | { kind: 'text'; text: string; tone: 'floresta' | 'lime' | 'surface' }
    | { kind: 'photo'; src: string; alt: string; w: number; h: number };

export type Post = {
    slug: string;
    topic: string;
    title: string;
    /** Summary under the title; also the meta description (keep in sync with blog.rs). */
    lead: string;
    /** ISO date, e.g. "2026-12-21". */
    publishedAt: string;
    cover: PostCover;
    body: PostBlock[];
    /** Last paragraph: one sentence and a link to the product page that shows the feature. */
    closing: { text: string; linkLabel: string; href: string };
    ctaTitle: string;
};
