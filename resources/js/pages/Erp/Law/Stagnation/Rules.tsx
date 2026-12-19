import { Head, Link } from '@inertiajs/react';

import FlashStatus from '../../../../components/law/cases/FlashStatus';
import { textLinkClass } from '../../../../components/law/cases/links';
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
        <section aria-labelledby="stagnation-rules-list" className="mb-8 max-w-3xl">
            <h2 id="stagnation-rules-list" className="sr-only">
                {t.title}
            </h2>
            {rules.length === 0 ? (
                <p className="rounded-card border border-border bg-warning-subtle p-4 text-sm text-warning-emphasis">
                    {t.empty}
                </p>
            ) : (
                <ul className="flex flex-col gap-3">
                    {rules.map((rule) => (
                        <RuleEditor key={`${rule.id}-${rule.days}`} rule={rule} />
                    ))}
                </ul>
            )}
        </section>
    );
}

export default function StagnationRules({ firm, rules, practice_areas }: Props) {
    const hasDefault = rules.some((rule) => rule.practice_area === null);
    const available = practice_areas.filter((area) => !rules.some((rule) => rule.practice_area === area.value));
    const canAdd = !hasDefault || available.length > 0;

    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />
            <FlashStatus />
            <div className="mb-6 flex max-w-3xl flex-col gap-3">
                <p className="text-sm text-foreground-muted">{t.intro}</p>
                <Link href="/erp/juridico/processos-parados" className={`${textLinkClass} self-start text-sm`}>
                    {t.back}
                </Link>
            </div>
            <RuleList rules={rules} />
            {canAdd && (
                <section aria-labelledby="stagnation-rule-new" className="max-w-3xl">
                    <h2 id="stagnation-rule-new" className="mb-3 font-serif text-xl text-foreground">
                        {t.add}
                    </h2>
                    <NewRuleForm
                        key={rules.map((rule) => rule.id).join('-')}
                        hasDefault={hasDefault}
                        available={available}
                    />
                </section>
            )}
        </ErpLayout>
    );
}
