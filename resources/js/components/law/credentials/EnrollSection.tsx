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

/** Enrollment: Cloud A3 (recommended) and, only once the firm admin opted in, an A1 `.pfx`. */
export default function EnrollSection({ canEnroll, a1Enabled }: { canEnroll: boolean; a1Enabled: boolean }) {
    return (
        <SectionCard id="cred-enroll" title={t.title} description={t.description}>
            {canEnroll ? (
                <div className="grid gap-4 md:grid-cols-2">
                    <EnrollOption
                        kind="cloud_a3"
                        title={t.cloudTitle}
                        badge={t.recommended}
                        tone="success"
                        description={t.cloudDescription}
                    >
                        <CloudA3EnrollDialog />
                    </EnrollOption>
                    <EnrollOption
                        kind="a1_pfx"
                        title={t.a1Title}
                        badge={t.optional}
                        tone="gold"
                        description={t.a1Description}
                    >
                        {a1Enabled ? (
                            <A1EnrollDialog />
                        ) : (
                            <Notice tone="info" data-cred="a1-disabled">
                                {t.a1Disabled}
                            </Notice>
                        )}
                    </EnrollOption>
                </div>
            ) : (
                <Notice tone="neutral">{t.noPermission}</Notice>
            )}
        </SectionCard>
    );
}
