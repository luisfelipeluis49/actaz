import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { DemoButton, Wrap } from '../../components/marketing/blocks';
import { ALL_TOPICS, matchesPost, type Post, postHref, POSTS, TOPICS } from '../../components/marketing/blog';
import { Art219Calendar, PostCard, TopicLabel } from '../../components/marketing/blog/PostCard';
import MarketingLayout from '../../layouts/MarketingLayout';

function SearchField({ query, onChange }: { query: string; onChange: (value: string) => void }) {
    return (
        <label className="flex min-h-[54px] max-w-[420px] flex-[1_1_320px] items-center gap-2.5 rounded-full border border-(--mk-field-border) bg-(--mk-card) px-5 text-base text-(--mk-muted) focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-(--mk-link)">
            <svg
                aria-hidden="true"
                width="18"
                height="18"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.8"
                strokeLinecap="round"
            >
                <circle cx="11" cy="11" r="7" />
                <path d="M20 20l-4-4" />
            </svg>
            <span className="sr-only">Buscar no blog</span>
            <input
                type="search"
                value={query}
                onChange={(event) => onChange(event.target.value)}
                placeholder="Buscar artigos"
                className="min-h-11 min-w-0 flex-1 border-0 bg-transparent text-(--mk-noite) outline-none"
            />
        </label>
    );
}

function TopicFilter({ topic, onChange }: { topic: string; onChange: (value: string) => void }) {
    return (
        <div role="group" aria-label="Filtrar por tema" className="flex flex-wrap gap-2.5">
            {TOPICS.map((item) => (
                <button
                    key={item}
                    type="button"
                    className="mk-chip"
                    aria-pressed={item === topic}
                    onClick={() => onChange(item)}
                >
                    {item}
                </button>
            ))}
        </div>
    );
}

function FeaturedPost({ post }: { post: Post }) {
    return (
        <Link
            href={postHref(post)}
            className="mk-post-card flex flex-wrap overflow-hidden rounded-[28px] bg-(--mk-noite) text-(--mk-salvia) no-underline"
        >
            <div
                aria-hidden="true"
                className="flex min-h-[340px] flex-[1_1_420px] flex-col justify-between gap-8 bg-(--mk-floresta) p-8 sm:p-10"
            >
                <span className="mk-h text-[clamp(72px,9vw,132px)] leading-[0.9] tracking-[-0.06em] text-(--mk-lime)">
                    Art. 219
                </span>
                <Art219Calendar className="max-w-[380px]" />
            </div>
            <div className="flex flex-[1.2_1_420px] flex-col justify-center gap-4 p-[clamp(28px,4vw,56px)]">
                <TopicLabel dark>{`Em destaque · ${post.topic}`}</TopicLabel>
                <h2 className="mk-h3 m-0 text-[clamp(30px,3.4vw,46px)] leading-[1.06]">{post.title}</h2>
                <p className="m-0 text-(--mk-muted-dark)">{post.lead}</p>
                <span className="mk-post-more mt-2 font-semibold text-(--mk-lime)">
                    Ler o artigo <span aria-hidden="true">→</span>
                </span>
            </div>
        </Link>
    );
}

function PostList({ topic, query }: { topic: string; query: string }) {
    const [featured, ...rest] = POSTS;
    const showFeatured = matchesPost(featured, topic, query);
    const posts = rest.filter((post) => matchesPost(post, topic, query));
    return (
        <section id="artigos" aria-label="Artigos" className="scroll-mt-4 pb-20 lg:pb-28">
            <Wrap className="flex flex-col gap-7">
                {showFeatured && <FeaturedPost post={featured} />}
                <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(min(320px,100%),1fr))] gap-x-6 gap-y-10 p-0">
                    {posts.map((post) => (
                        <li key={post.slug}>
                            <PostCard post={post} />
                        </li>
                    ))}
                </ul>
                <p role="status" className="m-0 text-(--mk-muted)">
                    {!showFeatured && posts.length === 0 ? 'Nenhum artigo encontrado para esta busca.' : ''}
                </p>
            </Wrap>
        </section>
    );
}

function DemoBand() {
    return (
        <section aria-labelledby="blog-cta" className="mk-dark py-16 lg:py-20">
            <Wrap className="flex flex-wrap items-center gap-x-16 gap-y-6">
                <h2 id="blog-cta" className="mk-h m-0 flex-[1_1_520px] text-[clamp(30px,3.4vw,44px)]">
                    Veja estes fluxos funcionando no ActaZ
                </h2>
                <DemoButton />
            </Wrap>
        </section>
    );
}

/** /blog: every article, with a text search and a topic filter that work without the server. */
export default function Blog() {
    const [query, setQuery] = useState('');
    const [topic, setTopic] = useState(ALL_TOPICS);
    return (
        <MarketingLayout>
            <section className="pt-16 pb-10 lg:pt-22">
                <Wrap className="flex flex-wrap items-end gap-x-16 gap-y-7">
                    <div className="flex flex-[1_1_560px] flex-col gap-4.5">
                        <TopicLabel>Blog do ActaZ</TopicLabel>
                        <h1 className="mk-h1 m-0 text-[clamp(42px,5.4vw,76px)]">
                            Prática jurídica, explicada com método
                        </h1>
                        <p className="mk-lead m-0 max-w-[560px]">
                            Guias sobre prazos, publicações, LGPD, sigilo e finanças do escritório, escritos por quem
                            constrói o sistema.
                        </p>
                    </div>
                    <SearchField query={query} onChange={setQuery} />
                </Wrap>
            </section>
            <section aria-label="Temas" className="pb-10">
                <Wrap>
                    <TopicFilter topic={topic} onChange={setTopic} />
                </Wrap>
            </section>
            <PostList topic={topic} query={query} />
            <DemoBand />
        </MarketingLayout>
    );
}
