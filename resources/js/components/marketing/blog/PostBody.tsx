import { Link } from '@inertiajs/react';

import type { Post, PostBlock } from './index';

function Points({ items }: { items: { t: string; d: string }[] }) {
    return (
        <ol className="m-0 flex list-none flex-col gap-3 p-0">
            {items.map((item, index) => (
                <li key={item.t} className="flex gap-3.5">
                    <span
                        aria-hidden="true"
                        className="mk-mono mt-1 grid size-[26px] flex-none place-items-center rounded-full bg-(--mk-floresta) text-[13px] text-(--mk-lime)"
                    >
                        {index + 1}
                    </span>
                    <span>
                        <strong className="font-semibold text-(--mk-noite)">{item.t}</strong> {item.d}
                    </span>
                </li>
            ))}
        </ol>
    );
}

function LawQuote({ source, text }: { source: string; text: string }) {
    return (
        <figure className="m-0 flex flex-col gap-2 rounded-[20px] border border-(--mk-border) bg-(--mk-card) px-7 py-6">
            <figcaption className="mk-mono text-xs tracking-[0.08em] text-(--mk-link) uppercase">{source}</figcaption>
            <blockquote className="m-0 text-xl leading-[1.45] font-medium text-(--mk-noite)">{text}</blockquote>
        </figure>
    );
}

function Block({ block }: { block: PostBlock }) {
    if (block.kind === 'h2') {
        return (
            <h2 id={block.id} className="mk-h m-0 mt-7 scroll-mt-6 text-[clamp(28px,3vw,36px)] text-(--mk-noite)">
                {block.text}
            </h2>
        );
    }
    if (block.kind === 'law') return <LawQuote source={block.source} text={block.text} />;
    if (block.kind === 'points') return <Points items={block.items} />;
    if (block.kind === 'pull') {
        return (
            <p className="mk-h m-0 my-3 text-[clamp(26px,3vw,34px)] leading-[1.15] text-(--mk-floresta)">
                {block.text}
            </p>
        );
    }
    return <p className="m-0">{block.text}</p>;
}

/** Article text: paragraphs, headings, law quotes, numbered points and the closing link. */
export function PostBody({ post }: { post: Post }) {
    return (
        <div className="mk-post-body flex max-w-[720px] min-w-0 flex-[999_1_560px] flex-col gap-5.5 text-[19px] leading-[1.65]">
            {post.body.map((block, index) => (
                <Block key={index} block={block} />
            ))}
            <p className="m-0">
                {post.closing.text}{' '}
                <Link href={post.closing.href} className="underline">
                    {post.closing.linkLabel}
                </Link>
                .
            </p>
            <p className="m-0 mt-3 border-t border-(--mk-border-strong) pt-5 text-[15px] text-(--mk-muted)">
                Este conteúdo é informativo e não substitui a análise do caso concreto nem a conferência das normas e do
                calendário de cada tribunal.
            </p>
        </div>
    );
}

/** "Neste artigo": anchors to every h2 of the post. */
export function PostToc({ post }: { post: Post }) {
    const headings = post.body.filter((block) => block.kind === 'h2');
    return (
        <nav
            aria-label="Neste artigo"
            className="flex max-w-[300px] flex-[1_1_220px] flex-col gap-1 rounded-[20px] bg-(--mk-surface) p-6 text-[15px]"
        >
            <span className="mk-mono pb-1.5 text-xs tracking-[0.08em] text-(--mk-muted) uppercase">Neste artigo</span>
            {headings.map((heading) => (
                <a
                    key={heading.id}
                    href={`#${heading.id}`}
                    className="flex min-h-11 items-center text-(--mk-noite) no-underline hover:underline"
                >
                    {heading.text}
                </a>
            ))}
        </nav>
    );
}
