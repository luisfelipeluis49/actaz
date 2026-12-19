import { Head, Link } from '@inertiajs/react';

import { Notice, PageFlash, SectionCard, textLink } from '../../../../components/adm/AdmUi';
import {
    TaxConfigForm,
    type TaxProfile,
    type WithholdingDefaults,
} from '../../../../components/adm/impostos/ConfigForm';
import { impostosPtBR as t } from '../../../../i18n/impostos';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    fiscal: { regime: string | null; tax_regime: string; revenue_recognition: string };
    profile: TaxProfile;
    withholding_defaults: WithholdingDefaults;
    client_types: string[];
    disclaimer: string;
}

const PAGE = '/erp/adm/impostos';

function RegimeSummary({ fiscal }: { fiscal: Props['fiscal'] }) {
    return (
        <SectionCard title={t.profile.regimeTitle} className="mb-6 text-sm">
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

export default function ImpostosConfig({ firm, fiscal, profile, withholding_defaults }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={t.configTitle}>
            <Head title={`${t.configTitle} — ActaZ`} />
            <PageFlash />
            <Notice tone="warning" role="note" className="mb-3 font-semibold">
                {t.disclaimer}
            </Notice>
            <p className="mb-4">
                <Link className={`${textLink} text-sm`} href={PAGE}>
                    {t.back}
                </Link>
            </p>
            <RegimeSummary fiscal={fiscal} />
            {fiscal.regime === null ? (
                <p className="rounded-card border border-border bg-surface px-4 py-6 text-sm text-foreground-muted">
                    {t.notApplicable}
                </p>
            ) : (
                <TaxConfigForm profile={profile} defaults={withholding_defaults} action={`${PAGE}/config`} />
            )}
        </ErpLayout>
    );
}
