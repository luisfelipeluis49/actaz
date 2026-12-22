import { Head, Link } from '@inertiajs/react';

import { Badge, buttonClasses, Section } from '../../../components/ui';
import { securityText } from '../../../i18n/security';
import ErpLayout from '../../../layouts/ErpLayout';

interface PostureCheck {
    key: string;
    label: string;
    ok: boolean;
    detail: string;
}

interface Props {
    checks: PostureCheck[];
    open_incidents: number;
    review_pending: boolean;
    gov_needs_review: boolean;
}

export default function SecurityPosture({ checks }: Props) {
    return (
        <ErpLayout
            title={securityText.securityPostureTitle}
            description="Itens de configuração que protegem o escritório e os dados dos clientes."
            actions={
                <Link href="/adm/seguranca" className={buttonClasses('secondary')}>
                    Configurar política
                </Link>
            }
        >
            <Head title={securityText.securityPostureTitle} />
            <Section title="Checklist de postura de segurança" className="max-w-3xl">
                <ul className="divide-y divide-border">
                    {checks.map((c) => (
                        <li key={c.key} className="flex items-start justify-between gap-4 py-3">
                            <div>
                                <p className="text-sm font-medium text-foreground">{c.label}</p>
                                <p className="text-xs text-foreground-muted">{c.detail}</p>
                            </div>
                            <Badge tone={c.ok ? 'success' : 'warning'}>{c.ok ? 'Conforme' : 'Atenção'}</Badge>
                        </li>
                    ))}
                </ul>
            </Section>
        </ErpLayout>
    );
}
