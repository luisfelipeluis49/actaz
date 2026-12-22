import { type FormEvent, useId, useState } from 'react';

import { formatEpochBR, publicApiText } from '../../../i18n/publicApi';
import { Badge, Button, Facts, Notice, Section, useConfirm } from '../../ui';
import { checkClass, errorText, mutedText } from '../AdmUi';
import type { McpServerProp } from './types';
import { useSubmit } from './useSubmit';

const t = publicApiText.mcp;
const URL = '/adm/api/mcp';

/** Firm opt-in for the read-only MCP server (#397). Everyone sees the state; administrators change it. */
export function McpSection({ mcp }: { mcp: McpServerProp }) {
    const badge = (
        <Badge tone={mcp.enabled ? 'success' : 'neutral'} dot data-mcp-status>
            {mcp.enabled ? t.statusOn : t.statusOff}
        </Badge>
    );
    return (
        <div data-section="mcp">
            <Section id="mcp-title" title={t.title} description={t.description} actions={badge}>
                <div className="space-y-4">
                    <McpFacts mcp={mcp} />
                    <LgpdDisclosure scope={mcp.scope_key} />
                    <McpControls mcp={mcp} />
                </div>
            </Section>
        </div>
    );
}

function McpFacts({ mcp }: { mcp: McpServerProp }) {
    return (
        <Facts
            items={[
                { label: t.endpoint, value: <code className="font-mono">{t.endpointValue(mcp.endpoint_path)}</code> },
                { label: t.scope, value: <code className="font-mono">{mcp.scope_key}</code> },
                { label: t.tools, value: t.toolCount(mcp.read_tool_count) },
                mcp.enabled && { label: t.enabledBy, value: mcp.enabled_by_name },
                mcp.enabled && {
                    label: t.enabledAt,
                    value: mcp.enabled_at === null ? null : formatEpochBR(mcp.enabled_at),
                },
            ]}
        />
    );
}

function LgpdDisclosure({ scope }: { scope: string }) {
    return (
        <Notice tone="warning" title={t.lgpdTitle} titleAs="h3" data-mcp-lgpd>
            <p className="mt-1">{t.lgpdRisk(scope)}</p>
            <p className="mt-2 font-semibold">{t.safeguardsTitle}</p>
            <ul className="list-disc space-y-0.5 pl-5">
                {t.safeguards.map((line) => (
                    <li key={line}>{line}</li>
                ))}
            </ul>
        </Notice>
    );
}

/** Each control is mounted per state, so the acknowledgement and its errors never outlive a change. */
function McpControls({ mcp }: { mcp: McpServerProp }) {
    if (!mcp.can_manage) return <p className={mutedText}>{t.adminOnly}</p>;
    return mcp.enabled ? <DisableButton /> : <EnableForm />;
}

function EnableForm() {
    const [acknowledged, setAcknowledged] = useState(false);
    const { submit, processing, errors, setErrors } = useSubmit();
    const onSubmit = (event: FormEvent) => {
        event.preventDefault();
        if (!acknowledged) return;
        submit('post', URL, { enabled: true, acknowledged: true }, () => setAcknowledged(false));
    };
    const onChange = (next: boolean) => {
        setAcknowledged(next);
        setErrors({});
    };
    return (
        <form onSubmit={onSubmit} noValidate className="space-y-3" data-form="mcp-enable">
            <Acknowledgement checked={acknowledged} onChange={onChange} error={errors.acknowledged} />
            <Button type="submit" loading={processing} loadingLabel={t.enabling} disabled={!acknowledged}>
                {t.enable}
            </Button>
        </form>
    );
}

type AckProps = { checked: boolean; onChange: (next: boolean) => void; error?: string };

function Acknowledgement({ checked, onChange, error }: AckProps) {
    const id = useId();
    return (
        <div className="space-y-1">
            <label className="flex items-start gap-3 text-sm text-foreground">
                <input
                    type="checkbox"
                    name="acknowledged"
                    checked={checked}
                    onChange={(e) => onChange(e.target.checked)}
                    aria-describedby={error ? `${id}-error` : undefined}
                    aria-invalid={error ? true : undefined}
                    className={`${checkClass} mt-0.5`}
                />
                <span>{t.acknowledge}</span>
            </label>
            {error && (
                <p id={`${id}-error`} role="alert" className={errorText}>
                    {error}
                </p>
            )}
        </div>
    );
}

function DisableButton() {
    const confirm = useConfirm();
    const { submit, processing } = useSubmit();
    const onClick = async () => {
        const yes = await confirm({
            title: t.disableTitle,
            description: t.disableBody,
            confirmLabel: t.disable,
            tone: 'danger',
        });
        if (yes) submit('post', URL, { enabled: false, acknowledged: false });
    };
    return (
        <Button variant="danger" loading={processing} loadingLabel={t.disabling} onClick={onClick}>
            {t.disable}
        </Button>
    );
}
