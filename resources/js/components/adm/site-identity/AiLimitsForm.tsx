import { Form } from '@inertiajs/react';

import { formatIsoDateBR } from '../../../i18n/cases';
import { siteIdentityText as text } from '../../../i18n/siteIdentity';
import { Button, Input, Section, Select } from '../../ui';
import { checkClass, errorText, labelClass, mutedText } from '../AdmUi';
import { cardWidth } from './fields';
import type { Identity } from './types';

const s = text.aiLimitsSettings;

function InlineError({ message, className = 'mt-1' }: { message?: string; className?: string }) {
    if (!message) return null;
    return (
        <p role="alert" className={`${className} ${errorText}`}>
            {message}
        </p>
    );
}

function ClassifierCheck({ enabled }: { enabled: boolean }) {
    return (
        <label className="flex items-start gap-2 text-sm text-foreground">
            <input
                type="checkbox"
                name="classifier_enabled"
                value="true"
                defaultChecked={enabled}
                className={`${checkClass} mt-0.5`}
            />
            <span>{s.classifierLabel}</span>
        </label>
    );
}

function LimitFields({ identity, errors }: { identity: Identity; errors: Record<string, string | undefined> }) {
    return (
        <>
            <div>
                <label htmlFor="ai_max_tier" className={`mb-1 block ${labelClass}`}>
                    {s.maxTierLabel}
                </label>
                <Select
                    id="ai_max_tier"
                    name="max_tier"
                    defaultValue={identity.ai_max_tier}
                    options={[...s.tierOptions]}
                />
                <InlineError message={errors.max_tier} />
            </div>
            <div>
                <label htmlFor="ai_monthly_token_budget" className={`mb-1 block ${labelClass}`}>
                    {s.budgetLabel}
                </label>
                <Input
                    id="ai_monthly_token_budget"
                    name="monthly_token_budget"
                    type="number"
                    min={0}
                    max={1000000000000}
                    step={1}
                    defaultValue={identity.ai_monthly_token_budget ?? ''}
                    placeholder={s.budgetPlaceholder}
                />
                <InlineError message={errors.monthly_token_budget} />
            </div>
            <ClassifierCheck enabled={identity.ai_classifier_enabled} />
        </>
    );
}

function LimitStatus({ identity }: { identity: Identity }) {
    return (
        <>
            <p className={mutedText}>{s.details}</p>
            <p className={mutedText}>
                {identity.ai_limits_confirmed_on
                    ? `${s.confirmed} ${formatIsoDateBR(identity.ai_limits_confirmed_on)}.`
                    : s.notConfirmed}
            </p>
            <p className="text-sm font-medium text-foreground">
                {s.monthlyUsageLabel} {identity.ai_monthly_tokens_used.toLocaleString('pt-BR')} {s.tokensSuffix}
            </p>
        </>
    );
}

/** Model tier, monthly token budget and classifier for the firm's AI usage. */
export function AiLimitsForm({ base, identity }: { base: string; identity: Identity }) {
    return (
        <Section title={s.title} as="h3" className={cardWidth}>
            <Form action={`${base}/ai-limits`} method="post" options={{ preserveScroll: true }}>
                {({ errors, processing }) => (
                    <div className="w-full space-y-3">
                        <LimitStatus identity={identity} />
                        <LimitFields identity={identity} errors={errors} />
                        <input
                            type="hidden"
                            name="transfer_settings_revision"
                            value={String(identity.transfer_settings_revision)}
                        />
                        <Button type="submit" variant="secondary" disabled={processing}>
                            {processing ? text.saving : s.saveAction}
                        </Button>
                        <InlineError message={errors.ai_limits} className="mt-2" />
                    </div>
                )}
            </Form>
        </Section>
    );
}
