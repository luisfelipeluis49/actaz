import { explanationText as t } from '../../../i18n/caseActExplanations';
import { SectionCard } from '../../deadlines/surface';
import ExplanationItem from './ExplanationItem';
import GenerateDraftForm from './GenerateDraftForm';
import type { CaseActExplanationView, ExplainableActView } from './types';

export type { CaseActExplanationView, ExplainableActView } from './types';

/**
 * Plain-language explanations of case acts for the client (#220, ADR 0082). Drafts are generated server-side under a
 * numeric-fact guard and need a lawyer's approval before reaching the Client Portal or WhatsApp. Never rendered on
 * sealed cases (Art. 189 CPC); the server also sends empty lists for them.
 */
export default function CaseActExplanationsSection({
    caseId,
    isSealed,
    canManage,
    explanations = [],
    explainableActs = [],
}: {
    caseId: number;
    isSealed: boolean;
    canManage: boolean;
    explanations?: CaseActExplanationView[];
    explainableActs?: ExplainableActView[];
}) {
    if (isSealed) return null;
    const canGenerate = canManage && explainableActs.length > 0;
    if (!canGenerate && explanations.length === 0) return null;
    return (
        <SectionCard id="case-act-explanations" title={t.section.title} description={t.section.subtitle}>
            <div className="space-y-5">
                {canGenerate && <GenerateDraftForm caseId={caseId} acts={explainableActs} />}
                {explanations.length === 0 ? (
                    <p className="text-sm text-foreground-muted">{t.section.empty}</p>
                ) : (
                    <ul aria-label={t.section.listLabel} className="divide-y divide-border">
                        {explanations.map((explanation) => (
                            <ExplanationItem
                                key={`${explanation.id}-${explanation.revision}`}
                                caseId={caseId}
                                explanation={explanation}
                                canManage={canManage}
                            />
                        ))}
                    </ul>
                )}
            </div>
        </SectionCard>
    );
}
