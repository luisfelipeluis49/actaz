import { Head } from '@inertiajs/react';

import { Lively } from '@/components/motion';
import { Notice, Section } from '@/components/ui';

import { LeadLink } from '../../../../components/deadlines/surface';
import FlashStatus from '../../../../components/law/cases/FlashStatus';
import { type AreaOption, NewRuleForm, RuleEditor, type RuleRow } from '../../../../components/stagnation/RuleForms';
import { stagnationStrings } from '../../../../i18n/stagnation';
import ErpLayout from '../../../../layouts/ErpLayout';

const t = stagnationStrings.rules;

interface Props {
    firm: { id: number; name: string };
    rules: RuleRow[];
    practice_areas: AreaOption[];
}

function RuleList({ rules }: { rules: RuleRow[] }) {
    return (
        <section aria-labelledby="stagnation-rules-list">
            <h2 id="stagnation-rules-list" className="sr-only">
                {t.title}
            </h2>
            {rules.length === 0 ? (
                <Notice tone="warning">{t.empty}</Notice>
            ) : (
                <Lively as="ul" className="flex flex-col gap-3">
                    {rules.map((rule) => (
                        <RuleEditor key={`${rule.id}-${rule.days}`} rule={rule} />
                    ))}
                </Lively>
            )}
        </section>
    );
}

export default function StagnationRules({ firm, rules, practice_areas }: Props) {
    const hasDefault = rules.some((rule) => rule.practice_area === null);
    const available = practice_areas.filter((area) => !rules.some((rule) => rule.practice_area === area.value));
    const canAdd = !hasDefault || available.length > 0;

    return (
        <ErpLayout
            firmName={firm.name}
            title={t.title}
            lead={<LeadLink href="/erp/juridico/processos-parados">‹ {t.back}</LeadLink>}
            description={t.intro}
        >
            <Head title={`${t.title} — ActaZ`} />
            <div className="max-w-3xl space-y-6">
                <FlashStatus className="" />
                <RuleList rules={rules} />
                {canAdd && (
                    <Section id="stagnation-rule-new" title={t.add} variant="plain">
                        <NewRuleForm
                            key={rules.map((rule) => rule.id).join('-')}
                            hasDefault={hasDefault}
                            available={available}
                        />
                    </Section>
                )}
            </div>
        </ErpLayout>
    );
}
