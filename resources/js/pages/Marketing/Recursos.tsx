import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { DemoButton, Icon, LinkButton, Photo, Wrap } from '../../components/marketing/blocks';
import { FEATURED, HELP_LINKS, STRIP_DAYS, TEASERS, type Teaser } from '../../components/marketing/recursos-data';
import MarketingLayout from '../../layouts/MarketingLayout';

function SoonPill() {
    return (
        <span className="self-start rounded-full bg-(--mk-lime) px-3 py-0.5 text-xs font-semibold text-(--mk-tinta)">
            Em breve
        </span>
    );
}

function FeaturedTeaser() {
    return (
        <article className="flex flex-wrap overflow-hidden rounded-[28px] bg-(--mk-noite) text-(--mk-salvia)">
            <div
                aria-hidden="true"
                className="flex min-h-[420px] flex-[1.2_1_480px] flex-col justify-between gap-6 bg-(--mk-floresta) p-12"
            >
                <span className="mk-h text-[clamp(80px,10vw,150px)] leading-[0.9] tracking-[-0.06em] text-(--mk-lime)">
                    Art. 219
                </span>
                <div className="grid max-w-[420px] grid-cols-7 gap-1.5">
                    {STRIP_DAYS.map((day) => (
                        <span
                            key={`${day.n}-${day.kind}`}
                            className={`mk-strip-${day.kind} flex h-[34px] items-center justify-center rounded-[7px] text-xs`}
                        >
                            {day.n}
                        </span>
                    ))}
                </div>
            </div>
            <div className="flex flex-[1_1_400px] flex-col justify-center gap-4.5 p-12">
                <SoonPill />
                <span className="text-[15px] font-semibold text-(--mk-lime)">{FEATURED.cat}</span>
                <h3 className="mk-h3 m-0 text-[clamp(34px,3.6vw,50px)]">{FEATURED.title}</h3>
                <p className="m-0 text-(--mk-muted-dark)">{FEATURED.text}</p>
            </div>
        </article>
    );
}

function TeaserMedia({ media }: { media: Teaser['media'] }) {
    if (media.kind === 'photo') {
        return (
            <Photo
                src={media.src}
                alt={media.alt}
                width={media.w}
                height={media.h}
                className="h-[230px] w-full rounded-[20px] object-cover"
            />
        );
    }
    return (
        <div
            aria-hidden="true"
            className={`flex h-[230px] items-end overflow-hidden rounded-[20px] p-6.5 ${media.className}`}
        >
            <span className="mk-h text-[64px] leading-[0.95] tracking-[-0.05em]">{media.text}</span>
        </div>
    );
}

function TeaserCard({ teaser }: { teaser: Teaser }) {
    return (
        <li className="flex flex-col gap-3.5">
            <TeaserMedia media={teaser.media} />
            <SoonPill />
            <span className="text-[15px] font-semibold text-(--mk-link)">{teaser.cat}</span>
            <h3 className="mk-h3 m-0 text-[30px] leading-[1.1]">{teaser.title}</h3>
            <p className="m-0 text-base text-(--mk-muted)">{teaser.text}</p>
        </li>
    );
}

const normalize = (value: string) =>
    value
        .normalize('NFD')
        .replace(/[\u0300-\u036f]/g, '')
        .toLowerCase();

function matches(query: string, item: { cat: string; title: string; text: string }) {
    const needle = normalize(query.trim());
    return needle === '' || normalize(`${item.cat} ${item.title} ${item.text}`).includes(needle);
}

function Articles({ query }: { query: string }) {
    const teasers = TEASERS.filter((teaser) => matches(query, teaser));
    const featured = matches(query, FEATURED);
    return (
        <section id="artigos" aria-labelledby="artigos-titulo" className="scroll-mt-4">
            <Wrap className="flex flex-col gap-10 pb-20 lg:pb-32">
                <div className="flex flex-col gap-2">
                    <h2 id="artigos-titulo" className="mk-h mk-h2-sm m-0">
                        Primeiros conteúdos
                    </h2>
                    <p className="mk-lead m-0 max-w-2xl">
                        Os guias abaixo estão em preparação. Ainda não há artigos publicados.
                    </p>
                </div>
                {featured && <FeaturedTeaser />}
                <ul className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(min(320px,100%),1fr))] gap-x-6 gap-y-10 p-0">
                    {teasers.map((teaser) => (
                        <TeaserCard key={teaser.title} teaser={teaser} />
                    ))}
                </ul>
                <p role="status" className="m-0 text-(--mk-muted)">
                    {!featured && teasers.length === 0 ? 'Nenhum conteúdo encontrado para esta busca.' : ''}
                </p>
            </Wrap>
        </section>
    );
}

function SearchField({ query, onChange }: { query: string; onChange: (value: string) => void }) {
    return (
        <label className="flex min-h-[54px] flex-[1_1_320px] items-center gap-2.5 rounded-full border border-[#7c8c84] bg-(--mk-card) px-5 text-base text-(--mk-muted) focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-(--mk-link)">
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
            <span className="sr-only">Buscar nos recursos</span>
            <input
                type="search"
                value={query}
                onChange={(event) => onChange(event.target.value)}
                placeholder="Buscar guias e artigos"
                className="min-h-11 flex-1 border-0 bg-transparent text-(--mk-noite) outline-none"
            />
        </label>
    );
}

function Help() {
    return (
        <section aria-labelledby="ajuda" className="bg-(--mk-surface) py-20 lg:py-30">
            <Wrap className="flex flex-col gap-11">
                <h2 id="ajuda" className="mk-h m-0 text-[clamp(36px,4.2vw,54px)]">
                    Ajuda e suporte
                </h2>
                <ul className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(240px,1fr))] gap-4 p-0">
                    {HELP_LINKS.map((item) => (
                        <li key={item.t}>
                            <Link
                                href={item.href}
                                className="flex min-h-[190px] flex-col gap-3 rounded-[20px] bg-(--mk-page) p-7 text-(--mk-noite) no-underline hover:bg-(--mk-card)"
                            >
                                <Icon d={item.icon} size={30} className="text-(--mk-link)" />
                                <strong className="text-xl font-semibold">{item.t}</strong>
                                <span className="text-base text-(--mk-muted)">{item.d}</span>
                            </Link>
                        </li>
                    ))}
                </ul>
            </Wrap>
        </section>
    );
}

function ContactBand() {
    return (
        <section aria-labelledby="recursos-contato" className="mk-dark py-20 lg:py-30">
            <Wrap className="flex flex-wrap items-center gap-x-20 gap-y-8">
                <h2 id="recursos-contato" className="mk-h m-0 flex-[1_1_520px] text-[clamp(34px,3.8vw,50px)]">
                    Dúvidas sobre prazos, LGPD ou sigilo? A equipe responde pelo canal de contato.
                </h2>
                <div className="flex flex-[1_1_300px] flex-wrap gap-3">
                    <DemoButton />
                    <LinkButton href="/seguranca" kind="ghost">
                        Segurança e LGPD
                    </LinkButton>
                </div>
            </Wrap>
        </section>
    );
}

/** /recursos: the editorial section is not published yet, so the cards are "Em breve" teasers. */
export default function Recursos() {
    const [query, setQuery] = useState('');
    return (
        <MarketingLayout>
            <section className="pt-20 lg:pt-30 pb-16">
                <Wrap className="flex flex-wrap items-end gap-x-20 gap-y-8">
                    <h1 className="mk-h1 m-0 flex-[1_1_640px]">Guias e ideias para a gestão de escritórios</h1>
                    <SearchField query={query} onChange={setQuery} />
                </Wrap>
            </section>
            <Articles query={query} />
            <Help />
            <ContactBand />
        </MarketingLayout>
    );
}
