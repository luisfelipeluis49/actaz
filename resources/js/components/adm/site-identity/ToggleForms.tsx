import { Form } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { formatIsoDateBR } from '../../../i18n/cases';
import { siteIdentityText as text } from '../../../i18n/siteIdentity';
import { Button, cn } from '../../ui';
import { checkClass, errorText, mutedText } from '../AdmUi';
import { formCard } from './fields';
import type { Identity } from './types';

/** The enable/disable settings of /adm/site-identity: website assistant, ERP AI, auto-run, Microsoft. */

type ToggleCardProps = {
    action: string;
    hidden: Record<string, string>;
    buttonLabel: string;
    errorKey: string;
    disabled?: boolean;
    className?: string;
    children: ReactNode;
};

function ToggleCard({ action, hidden, buttonLabel, errorKey, disabled = false, className, children }: ToggleCardProps) {
    return (
        <Form action={action} method="post" className={cn(formCard, className)} options={{ preserveScroll: true }}>
            {({ errors, processing }) => (
                <div>
                    {children}
                    {Object.entries(hidden).map(([name, value]) => (
                        <input key={name} type="hidden" name={name} value={value} />
                    ))}
                    <Button type="submit" variant="secondary" disabled={processing || disabled}>
                        {processing ? text.saving : buttonLabel}
                    </Button>
                    {errors[errorKey] && (
                        <p role="alert" className={`mt-2 ${errorText}`}>
                            {errors[errorKey]}
                        </p>
                    )}
                </div>
            )}
        </Form>
    );
}

const status = 'mt-1 mb-3 text-sm font-medium text-foreground';
const confirmedOn = (label: string, iso: string) => `${label} ${formatIsoDateBR(iso)}.`;

type ToggleProps = { base: string; identity: Identity };

export function WebsiteAssistantToggle({ base, identity }: ToggleProps) {
    const on = identity.website_assistant_enabled;
    const s = text.assistantSettings;
    return (
        <ToggleCard
            action={`${base}/website-assistant`}
            className="mt-4"
            hidden={{
                action: on ? 'disable' : 'enable',
                transfer_settings_revision: String(identity.transfer_settings_revision),
            }}
            buttonLabel={on ? s.disableAction : s.enableAction}
            errorKey="transfer_destination_countries"
        >
            <p className={`mb-2 ${mutedText}`}>{on ? s.enabledStatus : s.disabledStatus}</p>
        </ToggleCard>
    );
}

export function ErpAiToggle({ base, identity }: ToggleProps) {
    const on = identity.erp_ai_enabled;
    const s = text.erpAiSettings;
    return (
        <ToggleCard
            action={`${base}/erp-ai`}
            className="mt-6"
            hidden={{
                action: on ? 'disable' : 'enable',
                transfer_settings_revision: String(identity.transfer_settings_revision),
            }}
            buttonLabel={on ? s.disableAction : s.enableAction}
            errorKey="transfer_destination_countries"
        >
            <h2 className="font-serif text-xl">{s.title}</h2>
            <p className={`mt-1 ${mutedText}`}>{s.details}</p>
            <p className={`mt-2 ${mutedText}`}>
                {identity.erp_ai_confirmed_on ? confirmedOn(s.confirmed, identity.erp_ai_confirmed_on) : s.notConfirmed}
            </p>
            <p className={status}>{on ? s.enabledStatus : s.disabledStatus}</p>
        </ToggleCard>
    );
}

function AutoRunConfirm({ disabled }: { disabled: boolean }) {
    return (
        <label className="mb-3 flex items-start gap-2 text-sm text-foreground">
            <input
                type="checkbox"
                name="confirmed"
                value="true"
                required
                disabled={disabled}
                className={`${checkClass} mt-0.5`}
            />
            <span>{text.erpAiSettings.autoRunConfirmLabel}</span>
        </label>
    );
}

export function ErpAiAutoRunToggle({ base, identity }: ToggleProps) {
    const on = identity.erp_ai_auto_run_read_only;
    const s = text.erpAiSettings;
    return (
        <ToggleCard
            action={`${base}/erp-ai-auto-run`}
            className="mt-4"
            hidden={{
                action: on ? 'disable' : 'enable',
                transfer_settings_revision: String(identity.transfer_settings_revision),
            }}
            buttonLabel={on ? s.autoRunDisableAction : s.autoRunEnableAction}
            errorKey="erp_ai_auto_run_read_only"
            disabled={!identity.erp_ai_enabled}
        >
            <h3 className="font-serif text-lg">{s.autoRunTitle}</h3>
            <p className={`mt-1 ${mutedText}`}>{s.autoRunDetails}</p>
            {identity.erp_ai_auto_run_confirmed_on && (
                <p className={`mt-1 ${mutedText}`}>
                    {confirmedOn(s.autoRunConfirmed, identity.erp_ai_auto_run_confirmed_on)}
                </p>
            )}
            <p className={`mt-2 ${status}`}>{on ? s.autoRunEnabledStatus : s.autoRunDisabledStatus}</p>
            {!on && <AutoRunConfirm disabled={!identity.erp_ai_enabled} />}
        </ToggleCard>
    );
}

export function MicrosoftConnectorToggle({ base, identity }: ToggleProps) {
    const on = identity.microsoft_connector_enabled;
    const s = text.microsoftConnectorSettings;
    return (
        <ToggleCard
            action={`${base}/microsoft-connector`}
            className="mt-6"
            hidden={{
                action: on ? 'disable' : 'enable',
                microsoft_connector_revision: String(identity.microsoft_connector_revision),
            }}
            buttonLabel={on ? s.disableAction : s.enableAction}
            errorKey="microsoft_connector_revision"
        >
            <h2 className="font-serif text-xl">{s.title}</h2>
            <p className={`mt-1 ${mutedText}`}>{s.details}</p>
            <p className={`mt-2 ${mutedText}`}>
                {identity.microsoft_connector_confirmed_on
                    ? confirmedOn(s.confirmed, identity.microsoft_connector_confirmed_on)
                    : s.notConfirmed}
            </p>
            <p className={status}>{on ? s.enabledStatus : s.disabledStatus}</p>
        </ToggleCard>
    );
}
