import type { CSSProperties } from 'react';

import { cn } from '../ui';
import { SCREENS, type ScreenId, type Screen, type Shot } from './screens';

const BASE = '/images/marketing/screen-';

const srcSet = ({ name, width }: Shot) =>
    `${BASE}${name}-${width / 2}.avif ${width / 2}w, ${BASE}${name}-${width}.avif ${width}w`;

type Props = {
    id: ScreenId;
    /** The hero picture loads first; every other one waits until it is near the viewport. */
    priority?: boolean;
    /** Puts the caption over the picture, for places where its bottom edge leaves the section. */
    captionFirst?: boolean;
    className?: string;
};

function Picture({ screen, priority }: { screen: Screen; priority?: boolean }) {
    const { phone } = screen;
    return (
        <picture className="block overflow-hidden rounded-[14px] border border-(--mk-border-strong) bg-(--mk-page) shadow-[0_24px_60px_rgb(4_20_16/0.22)]">
            {phone && (
                <source
                    media="(max-width: 639px)"
                    type="image/avif"
                    srcSet={srcSet(phone)}
                    sizes={`min(92vw, ${phone.width / 2}px)`}
                    width={phone.width}
                    height={phone.height}
                />
            )}
            <source type="image/avif" srcSet={srcSet(screen)} sizes={`min(92vw, ${screen.width / 2}px)`} />
            <img
                src={`${BASE}${screen.name}.webp`}
                alt={screen.alt}
                width={screen.width}
                height={screen.height}
                loading={priority ? 'eager' : 'lazy'}
                fetchPriority={priority ? 'high' : undefined}
                decoding="async"
                className="block h-auto w-full"
            />
        </picture>
    );
}

/** One real ERP screen in the site's frame, captioned as fictitious data. Never upscaled. */
export default function ProductScreen({ id, priority, captionFirst, className }: Props) {
    const screen: Screen = SCREENS[id];
    const size = {
        '--mk-shot': `${screen.width / 2}px`,
        '--mk-shot-phone': `${(screen.phone ?? screen).width / 2}px`,
    } as CSSProperties;
    return (
        <figure className={cn('mk-shot flex w-full min-w-0 flex-col gap-3', className)} style={size}>
            <Picture screen={screen} priority={priority} />
            <figcaption
                className={cn(
                    'text-center text-[13px]',
                    // Over the hero photo the caption needs its own dark backing to stay readable.
                    captionFirst && 'order-first mx-auto rounded-full bg-[rgb(4_20_16/0.72)] px-3 py-1',
                )}
            >
                {screen.title} · Dados fictícios
            </figcaption>
        </figure>
    );
}
