import type { CSSProperties } from 'react';

import { cn } from '../ui';
import { CheckList, Icon, Wrap } from './blocks';
import { Wordmark } from './Brand';
import { Avatar, MockTable } from './mock';
import type { ProductModule } from './produtos-data';

type Mock = ProductModule['mock'];

/** Design size of the screen; it scales to the column, so the desktop layout never reflows. */
const FIT = { '--mk-fit-w': 620, '--mk-fit-h': 432 } as CSSProperties;

function MockChrome({ crumbs }: { crumbs: string }) {
    return (
        <div className="flex items-center justify-between gap-3 border-b border-(--mk-border) bg-(--mk-surface-row) px-4 py-3">
            <span className="flex items-center gap-2.5 text-[13px] text-(--mk-muted)">
                <Wordmark tone="light" className="text-xl text-(--mk-noite)" />
                {crumbs}
            </span>
            <span className="flex items-center gap-2.5 text-xs text-(--mk-muted)">
                Dados fictícios
                <Avatar initials="MS" />
            </span>
        </div>
    );
}

function MockToolbar({ mock }: { mock: Mock }) {
    return (
        <div className="flex flex-wrap items-center gap-2 px-4.5 pt-4 pb-1.5">
            <strong className="mk-h3 mr-auto text-[26px]">{mock.screen}</strong>
            {mock.chips.map((chip) => (
                <span
                    key={chip}
                    className="rounded-full border border-(--mk-border) px-2.5 py-1 text-xs text-(--mk-muted)"
                >
                    {chip}
                </span>
            ))}
            <span className="rounded-full bg-(--mk-floresta) px-3.5 py-1.5 text-[13px] font-semibold text-white">
                {mock.action}
            </span>
        </div>
    );
}

function AsideCard({ mock, side }: { mock: Mock; side: 'left' | 'right' }) {
    return (
        <div
            className={cn(
                'absolute -bottom-9 hidden w-72 flex-col gap-1.5 rounded-2xl bg-(--mk-noite) px-4.5 py-4 text-sm text-[#e3ece7] shadow-[0_24px_50px_rgb(10_46_38/0.3)] md:flex',
                side === 'right' ? '-right-6' : '-left-6',
            )}
        >
            <strong className="flex items-center gap-2 font-semibold text-(--mk-lime)">
                <Icon d="M5 12l5 5L20 7" size={16} stroke={2} />
                {mock.asideTitle}
            </strong>
            <span className="text-(--mk-muted-dark)">{mock.asideText}</span>
        </div>
    );
}

/** Decorative product screen (fictitious data). Hidden from assistive technology. */
function ProductMock({ mock, index }: { mock: Mock; index: number }) {
    const odd = index % 2 === 1;
    return (
        <div aria-hidden="true" className="relative w-full min-w-0 flex-[1.35_1_560px]">
            <div
                className={cn(
                    'rounded-[20px] p-2 shadow-[0_40px_90px_rgb(10_46_38/0.18)]',
                    odd ? 'bg-(--mk-border-strong)' : 'bg-(--mk-surface)',
                )}
            >
                <div className="mk-fit rounded-[10px] border border-(--mk-border-strong) sm:rounded-[14px]" style={FIT}>
                    <div className="mk-fit-stage bg-(--mk-card)">
                        <MockChrome crumbs={mock.crumbs} />
                        <MockToolbar mock={mock} />
                        <div className="mt-2">
                            <MockTable columns={mock.columns} rows={mock.rows} mono={mock.mono} />
                        </div>
                    </div>
                </div>
            </div>
            <AsideCard mock={mock} side={odd ? 'left' : 'right'} />
        </div>
    );
}

/** One module: text on one side, the screen on the other; the sides alternate and stack on mobile. */
export default function ProductSection({ item, index }: { item: ProductModule; index: number }) {
    const odd = index % 2 === 1;
    return (
        <section
            id={item.id}
            aria-labelledby={`${item.id}-titulo`}
            className={cn('scroll-mt-4 py-24 lg:py-32', odd ? 'bg-(--mk-surface)' : 'bg-(--mk-page)')}
        >
            <Wrap
                className={cn(
                    'flex flex-col items-center gap-x-18 gap-y-16',
                    odd ? 'lg:flex-row-reverse' : 'lg:flex-row',
                )}
            >
                <div className="flex w-full flex-[1_1_400px] flex-col gap-5">
                    <span className="flex items-center gap-2.5 text-base font-semibold text-(--mk-link)">
                        <Icon d={item.icon} size={22} stroke={1.7} />
                        {item.label}
                    </span>
                    <h2 id={`${item.id}-titulo`} className="mk-h m-0 text-[clamp(34px,3.8vw,52px)]">
                        {item.title}
                    </h2>
                    <p className="mk-lead m-0 max-w-[520px]">{item.lead}</p>
                    <CheckList
                        items={item.features.map((f) => (
                            <>
                                <strong className="font-semibold">{f.t}.</strong>{' '}
                                <span className="text-(--mk-muted)">{f.d}</span>
                            </>
                        ))}
                    />
                </div>
                <ProductMock mock={item.mock} index={index} />
            </Wrap>
        </section>
    );
}
