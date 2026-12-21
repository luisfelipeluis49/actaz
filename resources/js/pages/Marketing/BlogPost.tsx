import { Link, usePage } from '@inertiajs/react';

import { DemoButton, Wrap } from '../../components/marketing/blocks';
import {
    findPost,
    formatPostDate,
    type Post,
    POSTS,
    readingMinutes,
    relatedPosts,
} from '../../components/marketing/blog';
import { PostBody, PostToc } from '../../components/marketing/blog/PostBody';
import { Art219Calendar, PostCard, PostCoverArt } from '../../components/marketing/blog/PostCard';
import type { MarketingPageProps } from '../../components/marketing/types';
import MarketingLayout from '../../layouts/MarketingLayout';

function PostHeader({ post }: { post: Post }) {
    return (
        <Wrap className="flex max-w-[920px] flex-col gap-5 pt-12 pb-10 lg:pt-16">
            <nav aria-label="Você está em" className="mk-mono flex gap-2 text-[13px] tracking-[0.06em] uppercase">
                <Link href="/blog" className="flex min-h-11 items-center text-(--mk-link) no-underline hover:underline">
                    Blog
                </Link>
                <span aria-hidden="true" className="flex items-center text-(--mk-muted)">
                    /
                </span>
                <span className="flex items-center text-(--mk-muted)">{post.topic}</span>
            </nav>
            <h1 className="mk-h1 m-0 text-[clamp(38px,5vw,68px)] leading-[1.03]">{post.title}</h1>
            <p className="m-0 text-[22px] leading-[1.45] text-(--mk-muted)">{post.lead}</p>
            <div className="flex flex-wrap items-center gap-x-4.5 gap-y-2.5 pt-2 text-[15px] text-(--mk-muted)">
                <span className="flex items-center gap-2.5 font-medium text-(--mk-noite)">
                    <span
                        aria-hidden="true"
                        className="grid size-9 place-items-center rounded-full bg-(--mk-floresta) text-[13px] font-semibold text-(--mk-lime)"
                    >
                        AZ
                    </span>
                    Equipe ActaZ
                </span>
                <time dateTime={post.publishedAt}>{formatPostDate(post.publishedAt)}</time>
                <span>{`Leitura de ${readingMinutes(post)} min`}</span>
            </div>
        </Wrap>
    );
}

/** Wide cover under the header: the Art. 219 calendar, a large word or the photo. */
function PostHero({ post }: { post: Post }) {
    if (post.cover.kind === 'art219') {
        return (
            <Wrap>
                <div
                    aria-hidden="true"
                    className="flex flex-wrap items-end gap-x-16 gap-y-8 rounded-[28px] bg-(--mk-noite) p-[clamp(28px,4vw,56px)] text-(--mk-salvia)"
                >
                    <span className="mk-h flex-[1_1_320px] text-[clamp(84px,12vw,176px)] leading-[0.86] tracking-[-0.06em] text-(--mk-lime)">
                        Art. 219
                    </span>
                    <div className="flex flex-[1_1_380px] flex-col gap-3.5">
                        <span className="mk-mono text-[13px] tracking-[0.06em] text-(--mk-muted-dark-2) uppercase">
                            Março de 2027 · exemplo ilustrativo
                        </span>
                        <Art219Calendar />
                        <span className="text-sm text-(--mk-muted-dark)">
                            Publicação em 08/03, feriado em 26/03, vencimento no 15º dia útil: 30/03.
                        </span>
                    </div>
                </div>
            </Wrap>
        );
    }
    return (
        <Wrap>
            <PostCoverArt cover={post.cover} sizes="(min-width: 1240px) 1144px, 100vw" wide />
        </Wrap>
    );
}

function MorePosts({ post }: { post: Post }) {
    return (
        <section aria-labelledby="mais-artigos" className="bg-(--mk-surface) py-16 lg:py-20">
            <Wrap className="flex flex-col gap-9">
                <div className="flex flex-wrap items-baseline justify-between gap-x-6 gap-y-3">
                    <h2 id="mais-artigos" className="mk-h m-0 text-[clamp(30px,3.4vw,44px)]">
                        Continue lendo
                    </h2>
                    <Link
                        href="/blog"
                        className="flex min-h-11 items-center font-semibold text-(--mk-link) no-underline hover:underline"
                    >
                        Todos os artigos <span aria-hidden="true">&nbsp;→</span>
                    </Link>
                </div>
                <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(min(320px,100%),1fr))] gap-x-6 gap-y-10 p-0">
                    {relatedPosts(post).map((item) => (
                        <li key={item.slug}>
                            <PostCard post={item} showLead={false} />
                        </li>
                    ))}
                </ul>
            </Wrap>
        </section>
    );
}

function DemoBand({ title }: { title: string }) {
    return (
        <section aria-labelledby="artigo-cta" className="mk-dark py-16 lg:py-20">
            <Wrap className="flex flex-wrap items-center gap-x-16 gap-y-6">
                <h2 id="artigo-cta" className="mk-h m-0 flex-[1_1_520px] text-[clamp(30px,3.4vw,44px)]">
                    {title}
                </h2>
                <DemoButton />
            </Wrap>
        </section>
    );
}

type BlogPostProps = MarketingPageProps & { slug: string };

/** /blog/{slug}: one article. The server only sends slugs it knows, so the fallback never shows. */
export default function BlogPost() {
    const { slug } = usePage<BlogPostProps>().props;
    const post = findPost(slug) ?? POSTS[0];
    return (
        <MarketingLayout article={{ headline: post.title, description: post.lead, datePublished: post.publishedAt }}>
            <article>
                <PostHeader post={post} />
                <PostHero post={post} />
                <Wrap className="flex flex-wrap items-start gap-x-20 gap-y-10 pt-14 pb-20 lg:pb-24">
                    <PostToc post={post} />
                    <PostBody post={post} />
                </Wrap>
            </article>
            <MorePosts post={post} />
            <DemoBand title={post.ctaTitle} />
        </MarketingLayout>
    );
}
