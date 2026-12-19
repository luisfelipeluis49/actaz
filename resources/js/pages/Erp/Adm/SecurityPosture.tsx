import { Head, Link } from '@inertiajs/react';

import { textLink } from '../../../components/adm/AdmUi';
import { Badge, Card, CardContent, CardHeader, CardTitle } from '../../../components/ui';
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
        <ErpLayout title={securityText.securityPostureTitle}>
            <Head title={securityText.securityPostureTitle} />
            <Card className="max-w-3xl">
                <CardHeader className="flex-row flex-wrap items-center justify-between gap-2">
                    <CardTitle as="h2">Checklist de postura de segurança</CardTitle>
                    <Link href="/adm/seguranca" className={`${textLink} text-sm`}>
                        Configurar política
                    </Link>
                </CardHeader>
                <CardContent>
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
                </CardContent>
            </Card>
        </ErpLayout>
    );
}
