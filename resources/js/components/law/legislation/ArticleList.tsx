import { legalAuthoritiesText as authText } from '../../../i18n/legalAuthorities';
import { legislationText as text } from '../../../i18n/legislation';
import { EmptyState, SectionCard } from '../../deadlines/surface';
import { Badge, cn } from '../../ui';
import { OfficialSourceLink } from '../authorities/AuthorityBits';
import { type Alinea, type Inciso, parseIncisos, parseParagraphs, paragraphLabel, type Paragraph } from './structure';
import type { NormArticleItem } from './types';

const t = text.show;

interface ProvisionFlags {
    text: string;
    redacao_dada_por: string | null;
    revoked: boolean;
}

/** Inline "Revogado" badge and "Redação dada por …" note for an inciso, alínea or paragraph. */
function ProvisionTags({ provision }: { provision: ProvisionFlags }) {
    return (
        <>
            {provision.revoked && (
                <Badge tone="danger" className="ml-2 align-middle" data-provision-revoked>
                    {t.revoked}
                </Badge>
            )}
            {provision.redacao_dada_por && (
                <span className="ml-1 text-xs text-warning-emphasis" data-provision-redacao>
                    ({t.redacaoDadaPor(provision.redacao_dada_por)})
                </span>
            )}
        </>
    );
}

function ProvisionText({ provision }: { provision: ProvisionFlags }) {
    return <span className={cn(provision.revoked && 'text-foreground-muted line-through')}>{provision.text}</span>;
}

function AlineaList({ alineas }: { alineas: Alinea[] }) {
    if (alineas.length === 0) return null;
    return (
        <ol className="mt-1 list-none space-y-1 pl-5">
            {alineas.map((alinea, index) => (
                <li key={`${alinea.letter}-${index}`} data-alinea={alinea.letter}>
                    <span className="font-semibold">{alinea.letter})</span> <ProvisionText provision={alinea} />
                    <ProvisionTags provision={alinea} />
                </li>
            ))}
        </ol>
    );
}

function IncisoList({ incisos }: { incisos: Inciso[] }) {
    if (incisos.length === 0) return null;
    return (
        <ol aria-label={t.incisosLabel} className="list-none space-y-1.5 pl-4">
            {incisos.map((inciso, index) => (
                <li key={`${inciso.number}-${index}`} data-inciso={inciso.number}>
                    <span className="font-semibold">{inciso.number} –</span> <ProvisionText provision={inciso} />
                    <ProvisionTags provision={inciso} />
                    <AlineaList alineas={inciso.alineas} />
                </li>
            ))}
        </ol>
    );
}

function ParagraphList({ paragraphs }: { paragraphs: Paragraph[] }) {
    if (paragraphs.length === 0) return null;
    return (
        <ul aria-label={t.paragraphsLabel} className="list-none space-y-2">
            {paragraphs.map((paragraph, index) => (
                <li key={`${paragraph.number}-${index}`} data-paragraph={paragraph.number}>
                    <p>
                        <span className="font-semibold">{paragraphLabel(paragraph.number)}.</span>{' '}
                        <ProvisionText provision={paragraph} />
                        <ProvisionTags provision={paragraph} />
                    </p>
                    <div className="mt-1.5">
                        <IncisoList incisos={paragraph.incisos} />
                    </div>
                </li>
            ))}
        </ul>
    );
}

function ArticleHeader({ article }: { article: NormArticleItem }) {
    return (
        <div className="flex flex-wrap items-center gap-2">
            <h3 id={`${article.anchor_id}-label`} className="font-serif text-lg font-semibold text-foreground">
                {article.article_label}
            </h3>
            {article.revoked && (
                <Badge tone="danger" dot data-article-revoked>
                    {t.revoked}
                </Badge>
            )}
            {article.redacao_dada_por && (
                <Badge tone="warning" dot className="whitespace-normal" data-article-redacao>
                    {t.redacaoDadaPor(article.redacao_dada_por)}
                </Badge>
            )}
        </div>
    );
}

function ArticleFooter({ article }: { article: NormArticleItem }) {
    return (
        <p className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-foreground-muted">
            <span className="tabular-nums" data-retrieved-at>
                {authText.retrievedOn(article.fetched_on_br)}
            </span>
            <OfficialSourceLink
                url={article.source_url}
                fallback={<span className="text-foreground-muted">{authText.noSafeSource}</span>}
            />
        </p>
    );
}

/** One article, addressable by `#art-{key}` so Assistente citations jump straight to it. */
function ArticleEntry({ article }: { article: NormArticleItem }) {
    return (
        <article
            id={article.anchor_id}
            aria-labelledby={`${article.anchor_id}-label`}
            data-article={article.article_key}
            className="scroll-mt-24 space-y-3 rounded-control border border-border bg-surface p-4 target:ring-2 target:ring-primary"
        >
            <ArticleHeader article={article} />
            {article.revoked && article.revoked_by && (
                <p role="note" className="text-xs font-medium text-danger-emphasis" data-revoked-by>
                    {t.revokedBy(article.revoked_by)}
                </p>
            )}
            <div className="space-y-2 font-serif text-base leading-relaxed text-foreground">
                <p data-caput className={cn(article.revoked && 'text-foreground-muted line-through')}>
                    {article.caput}
                </p>
                <IncisoList incisos={parseIncisos(article.incisos_json)} />
                <ParagraphList paragraphs={parseParagraphs(article.paragraphs_json)} />
            </div>
            <ArticleFooter article={article} />
        </article>
    );
}

/** "Dispositivos / Artigos": the stored articles in order, with structure and per-article provenance. */
export function ArticleList({ articles }: { articles: NormArticleItem[] }) {
    return (
        <SectionCard id="norm-articles" title={t.articlesTitle} description={t.articlesDescription}>
            {articles.length === 0 ? (
                <EmptyState>
                    <span data-articles-empty>{t.articlesEmpty}</span>
                </EmptyState>
            ) : (
                <div className="space-y-4">
                    {articles.map((article) => (
                        <ArticleEntry key={article.id} article={article} />
                    ))}
                </div>
            )}
        </SectionCard>
    );
}
