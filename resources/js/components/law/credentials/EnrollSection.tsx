import type { ReactNode } from 'react';

import { credentialsText } from '../../../i18n/filingCredentials';
import { Badge, type BadgeTone } from '../../ui';
import { Notice, SectionCard } from '../../deadlines/surface';
import A1EnrollDialog from './A1EnrollDialog';
import CloudA3EnrollDialog from './CloudA3EnrollDialog';

const t = credentialsText.enroll;

type OptionProps = {
    kind: string;
    title: string;
    badge: string;
    tone: BadgeTone;
    description: string;
    children: ReactNode;
};

function EnrollOption({ kind, title, badge, tone, description, children }: OptionProps) {
    return (
        <div className="space-y-3 rounded-card border border-border bg-surface p-4" data-enroll={kind}>
            <div className="flex flex-wrap items-center gap-2">
                <h3 className="text-base font-semibold text-foreground">{title}</h3>
                <Badge tone={tone}>{badge}</Badge>
            </div>
            <p className="text-sm text-foreground-muted">{description}</p>
            {children}
        </div>
    );
}

function CloudA3Option({ available }: { available: boolean }) {
    return (
        <EnrollOption
            kind="cloud_a3"
            title={t.cloudTitle}
            badge={available ? t.recommended : t.unavailable}
            tone={available ? 'success' : 'neutral'}
            description={t.cloudDescription}
        >
            {available ? (
                <CloudA3EnrollDialog />
            ) : (
                <Notice tone="info" data-cred="cloud-a3-unavailable">
                    {t.cloudUnavailable}
                </Notice>
            )}
        </EnrollOption>
    );
}

function A1Option({ enabled, cpfOnFile }: { enabled: boolean; cpfOnFile: boolean }) {
    return (
        <EnrollOption kind="a1_pfx" title={t.a1Title} badge={t.optional} tone="gold" description={t.a1Description}>
            {!enabled ? (
                <Notice tone="info" data-cred="a1-disabled">
                    {t.a1Disabled}
                </Notice>
            ) : cpfOnFile ? (
                <A1EnrollDialog />
            ) : (
                <Notice tone="warning" data-cred="a1-cpf-missing">
                    {t.a1CpfMissing}
                </Notice>
            )}
        </EnrollOption>
    );
}

/** Enrollment: Cloud A3 (when a provider account is configured) and, once the firm opted in, an A1 `.pfx`. */
export default function EnrollSection({
    canEnroll,
    a1Enabled,
    ownCpfOnFile,
    cloudA3Available = false,
}: {
    canEnroll: boolean;
    a1Enabled: boolean;
    ownCpfOnFile: boolean;
    cloudA3Available?: boolean;
}) {
    return (
        <SectionCard id="cred-enroll" title={t.title} description={t.description}>
            {canEnroll ? (
                <div className="grid gap-4 md:grid-cols-2">
                    <CloudA3Option available={cloudA3Available} />
                    <A1Option enabled={a1Enabled} cpfOnFile={ownCpfOnFile} />
                </div>
            ) : (
                <Notice tone="neutral">{t.noPermission}</Notice>
            )}
        </SectionCard>
    );
}
