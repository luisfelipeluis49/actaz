import { agentesQueCitamFontes } from './posts/agentes-que-citam-fontes';
import { djenDjesDomicilio } from './posts/djen-djes-domicilio';
import { honorariosDeSucumbencia } from './posts/honorarios-de-sucumbencia';
import { pedidoDeTitularLgpd } from './posts/pedido-de-titular-lgpd';
import { prazosProcessuaisIa } from './posts/prazos-processuais-ia';
import { segredoDeJustica } from './posts/segredo-de-justica';
import { taxaDeExito } from './posts/taxa-de-exito';
import type { Post, PostBlock } from './types';

/** The first post is the featured one on /blog. Slugs must match `BLOG_POSTS` in blog.rs. */
export const POSTS: Post[] = [
    prazosProcessuaisIa,
    pedidoDeTitularLgpd,
    djenDjesDomicilio,
    agentesQueCitamFontes,
    segredoDeJustica,
    honorariosDeSucumbencia,
    taxaDeExito,
];

export const ALL_TOPICS = 'Todos';
export const TOPICS = [ALL_TOPICS, ...new Set(POSTS.map((post) => post.topic))];

export const postHref = (post: Post) => `/blog/${post.slug}`;

export function findPost(slug: string): Post | undefined {
    return POSTS.find((post) => post.slug === slug);
}

/** The next posts in publication order, wrapping around; never the post itself. */
export function relatedPosts(post: Post, count = 3): Post[] {
    const index = POSTS.indexOf(post);
    return Array.from({ length: count }, (_, offset) => POSTS[(index + 1 + offset) % POSTS.length]);
}

function blockText(block: PostBlock): string {
    if (block.kind === 'points') return block.items.map((item) => `${item.t} ${item.d}`).join(' ');
    return block.text;
}

const WORDS_PER_MINUTE = 200;

/** Whole minutes to read the lead and the body, at least one. */
export function readingMinutes(post: Post): number {
    const text = [post.lead, ...post.body.map(blockText), post.closing.text].join(' ');
    return Math.max(1, Math.round(text.split(/\s+/).length / WORDS_PER_MINUTE));
}

const MONTHS = [
    'janeiro',
    'fevereiro',
    'março',
    'abril',
    'maio',
    'junho',
    'julho',
    'agosto',
    'setembro',
    'outubro',
    'novembro',
    'dezembro',
];

/** "2026-12-21" as "21 de dezembro de 2026"; no Date, so SSR and the browser always agree. */
export function formatPostDate(iso: string): string {
    const [year, month, day] = iso.split('-').map(Number);
    return `${day} de ${MONTHS[month - 1]} de ${year}`;
}

const normalize = (value: string) => value.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();

/** Accent-insensitive match on topic, title and lead; an empty query matches everything. */
export function matchesPost(post: Post, topic: string, query: string): boolean {
    if (topic !== ALL_TOPICS && post.topic !== topic) return false;
    const needle = normalize(query.trim());
    return needle === '' || normalize(`${post.topic} ${post.title} ${post.lead}`).includes(needle);
}

export type CalendarDay = { n: number; kind: 'pub' | 'day' | 'weekend' | 'holiday' | 'due' };

/** 8 to 30 March 2027 (8 March is a Monday): published on the 8th, Good Friday on the 26th, due on the 30th. */
export const ART_219_DAYS: CalendarDay[] = Array.from({ length: 23 }, (_, index): CalendarDay => {
    const n = index + 8;
    if (n === 8) return { n, kind: 'pub' };
    if (n === 26) return { n, kind: 'holiday' };
    if (n === 30) return { n, kind: 'due' };
    return { n, kind: (n - 8) % 7 >= 5 ? 'weekend' : 'day' };
});

export type { Post, PostBlock, PostCover } from './types';
