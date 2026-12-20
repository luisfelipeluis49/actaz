import { formatIsoDateBR } from '../../i18n/cases';
import { explanationText } from '../../i18n/caseActExplanations';
import type { PortalCaseActExplanationView } from '../law/explanations/types';
import { Badge, Card, CardTitle } from '../ui';

export type { PortalCaseActExplanationView } from '../law/explanations/types';

const t = explanationText.portal;

function ExplanationCard({ item }: { item: PortalCaseActExplanationView }) {
    return (
        <li data-portal-explanation={item.id} className="rounded-control bg-surface-subtle p-4">
            <div className="flex flex-wrap items-center gap-2">
                <Badge tone="info">{item.act_kind_label}</Badge>
                {item.act_date && (
                    <time dateTime={item.act_date} className="text-xs font-medium text-foreground-muted tabular-nums">
                        {formatIsoDateBR(item.act_date)}
                    </time>
                )}
            </div>
            <p className="mt-2 text-sm leading-relaxed whitespace-pre-wrap text-foreground">{item.explanation}</p>
            <p className="mt-2 text-xs text-foreground-muted">{t.reviewed}</p>
        </li>
    );
}

/** "O que aconteceu no seu processo": approved plain-language explanations only (#220). Hidden when empty. */
export default function PortalActExplanations({ explanations }: { explanations?: PortalCaseActExplanationView[] }) {
    if (!explanations || explanations.length === 0) return null;
    return (
        <Card as="section" aria-labelledby="portal-act-explanations" className="p-5">
            <CardTitle as="h2" id="portal-act-explanations">
                {t.title}
            </CardTitle>
            <p className="mt-1 text-sm text-foreground-muted">{t.intro}</p>
            <ul aria-label={t.listLabel} className="mt-3 space-y-3">
                {explanations.map((item) => (
                    <ExplanationCard key={item.id} item={item} />
                ))}
            </ul>
        </Card>
    );
}
