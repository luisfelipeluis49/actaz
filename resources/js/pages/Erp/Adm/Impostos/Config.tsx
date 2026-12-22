import { Head, Link } from '@inertiajs/react';

import { Notice, PageFlash, SectionCard, textLink } from '../../../../components/adm/AdmUi';
import {
    TaxConfigForm,
    type TaxProfile,
    type WithholdingDefaults,
} from '../../../../components/adm/impostos/ConfigForm';
import { EmptyState } from '../../../../components/ui';
import { impostosPtBR as t } from '../../../../i18n/impostos';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    fiscal: {
        regime: string | null;
        tax_regime: string;
        revenue_recognition: string;
    };
    profile: TaxProfile;
    withholding_defaults: WithholdingDefaults;
    client_types: string[];
    disclaimer: string;
}

const PAGE = '/erp/adm/impostos';

function RegimeSummary({ fiscal }: { fiscal: Props['fiscal'] }) {
    return (
        <SectionCard title={t.profile.regimeTitle} className="text-sm">
            <p className="text-foreground">
                {fiscal.regime ? t.regime[fiscal.regime] : '—'} ·{' '}
                {t.basis[fiscal.revenue_recognition] ?? fiscal.revenue_recognition}
            </p>
            <p className="mt-1 text-foreground-muted">{t.profile.regimeNote}</p>
            <Link className={`${textLink} mt-1 inline-block`} href="/erp/financeiro">
                {t.profile.financeLink}
            </Link>
        </SectionCard>
    );
}

function BackToReport() {
    return (
        <Link className={textLink} href={PAGE}>
            {t.back}
        </Link>
    );
}

export default function ImpostosConfig({ firm, fiscal, profile, withholding_defaults }: Props) {
    return (
        <ErpLayout
            firmName={firm.name}
            title={t.configTitle}
            lead={<BackToReport />}
            description="Alíquotas, vencimentos e retenções usados na estimativa mensal."
        >
            <Head title={`${t.configTitle} — ActaZ`} />
            <div className="space-y-6">
                <PageFlash className="" />
                <Notice tone="warning" role="note" className="font-semibold">
                    {t.disclaimer}
                </Notice>
                <RegimeSummary fiscal={fiscal} />
                {fiscal.regime === null ? (
                    <EmptyState title={t.notApplicable} />
                ) : (
                    <TaxConfigForm profile={profile} defaults={withholding_defaults} action={`${PAGE}/config`} />
                )}
            </div>
        </ErpLayout>
    );
}
