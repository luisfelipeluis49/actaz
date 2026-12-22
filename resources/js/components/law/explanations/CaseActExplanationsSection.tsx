import { Lively } from '@/components/motion';
import { Section } from '@/components/ui';

import { explanationText as t } from '../../../i18n/caseActExplanations';
import FormFromButton from '../cases/FormFromButton';
import ExplanationItem from './ExplanationItem';
import GenerateDraftForm from './GenerateDraftForm';
import type { CaseActExplanationView, ExplainableActView } from './types';

export type { CaseActExplanationView, ExplainableActView } from './types';

/** How many texts wait for a lawyer; without any text, that there is none. */
function standing(explanations: CaseActExplanationView[]): string {
    if (explanations.length === 0) return t.section.empty;
    return t.section.waiting(explanations.filter(({ status }) => status === 'draft').length);
}

type ListProps = { caseId: number; explanations: CaseActExplanationView[]; canManage: boolean };

function ExplanationList({ caseId, explanations, canManage }: ListProps) {
    if (explanations.length === 0) return null;
    return (
        <Lively aria-label={t.section.listLabel} className="divide-y divide-border">
            {explanations.map((explanation) => (
                <ExplanationItem key={explanation.id} caseId={caseId} explanation={explanation} canManage={canManage} />
            ))}
        </Lively>
    );
}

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
        <Section id="case-act-explanations" title={t.section.title} description={t.section.subtitle}>
            <div className="space-y-5">
                {canGenerate && (
                    <FormFromButton
                        button={t.generate.open}
                        form={(close) => <GenerateDraftForm caseId={caseId} acts={explainableActs} onDone={close} />}
                    >
                        {standing(explanations)}
                    </FormFromButton>
                )}
                <ExplanationList caseId={caseId} explanations={explanations} canManage={canManage} />
            </div>
        </Section>
    );
}
