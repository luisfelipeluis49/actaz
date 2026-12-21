import { Link } from '@inertiajs/react';

import { cn } from '../../ui';
import { Photo } from '../blocks';
import { ART_219_DAYS, type Post, type PostCover, postHref } from './index';

const TEXT_TONES = {
    floresta: 'bg-(--mk-floresta) text-(--mk-lime)',
    lime: 'bg-(--mk-lime) text-(--mk-noite)',
    surface: 'bg-(--mk-surface) text-(--mk-floresta)',
};

/** March 2027 strip that illustrates the working-day count (decorative; the article explains it). */
export function Art219Calendar({ className }: { className?: string }) {
    return (
        <div className={cn('mk-mono grid grid-cols-7 gap-1.5 text-center text-[13px]', className)}>
            {ART_219_DAYS.map((day) => (
                <span key={day.n} className={`mk-strip-${day.kind} rounded-lg py-2`}>
                    {day.n}
                </span>
            ))}
        </div>
    );
}

type CoverProps = { cover: PostCover; sizes?: string; /** Article hero: wider and larger. */ wide?: boolean };

/** Cover of a card (16:10) or of an article (5:2 from tablets up): a photo, a large word or the Art. 219 mark. */
export function PostCoverArt({ cover, sizes, wide }: CoverProps) {
    const shape = wide ? 'aspect-[16/10] rounded-[28px] sm:aspect-[5/2]' : 'aspect-[16/10] rounded-[20px]';
    if (cover.kind === 'photo') {
        return (
            <Photo
                src={cover.src}
                alt={cover.alt}
                width={cover.w}
                height={cover.h}
                sizes={sizes}
                eager={wide}
                className={cn('block h-auto w-full object-cover', shape)}
            />
        );
    }
    const text = cover.kind === 'art219' ? 'Art. 219' : cover.text;
    const tone = cover.kind === 'art219' ? TEXT_TONES.floresta : TEXT_TONES[cover.tone];
    return (
        <div
            aria-hidden="true"
            className={cn('flex items-end', wide ? 'p-[clamp(28px,4vw,56px)]' : 'p-6', shape, tone)}
        >
            <span
                className={cn(
                    'mk-h leading-none tracking-[-0.05em]',
                    wide ? 'text-[clamp(72px,11vw,160px)]' : 'text-[clamp(44px,5vw,64px)]',
                )}
            >
                {text}
            </span>
        </div>
    );
}

export function TopicLabel({ children, dark }: { children: string; dark?: boolean }) {
    return (
        <span
            className={cn(
                'mk-mono text-xs tracking-[0.08em] uppercase',
                dark ? 'text-(--mk-lime)' : 'text-(--mk-link)',
            )}
        >
            {children}
        </span>
    );
}

/** One article in a grid. The whole card is the link; `showLead` adds the summary. */
export function PostCard({ post, showLead = true }: { post: Post; showLead?: boolean }) {
    return (
        <Link href={postHref(post)} className="mk-post-card flex flex-col gap-3.5 text-(--mk-noite) no-underline">
            <PostCoverArt cover={post.cover} sizes="(min-width: 1024px) 400px, 100vw" />
            <TopicLabel>{post.topic}</TopicLabel>
            <h3 className="mk-h3 m-0 text-[26px] leading-[1.12]">{post.title}</h3>
            {showLead && <p className="m-0 text-base text-(--mk-muted)">{post.lead}</p>}
            <span className="mk-post-more text-[15px] font-semibold text-(--mk-link)">
                Ler o artigo <span aria-hidden="true">→</span>
            </span>
        </Link>
    );
}
