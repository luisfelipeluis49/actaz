import { Head, Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { SectionCard, textLink } from '../../../../components/adm/AdmUi';
import { PageFlash } from '../../../../components/PageFlash';
import { type IssAnswers, TaxConfigForm, type TaxProfile } from '../../../../components/adm/impostos/ConfigForm';
import { RegimeForm } from '../../../../components/adm/impostos/RegimeForm';
import { TAX_PAGE } from '../../../../components/adm/impostos/TaxReport';
import type {
    FirmCertificateSummary,
    FirmNfseSettings,
    IssSettings,
    ProviderRoute,
} from '../../../../components/finance/part-b/invoicing-types';
import { IssSettingsForm } from '../../../../components/finance/part-b/InvoicingForms';
import type { FiscalSettings } from '../../../../components/finance/part-b/ledger-types';
import { NfseSettingsCard } from '../../../../components/finance/part-b/NfseSettingsCard';
import { financeText } from '../../../../i18n/finance';
import { impostosPtBR as t, TAX_SETTINGS } from '../../../../i18n/impostos';
import { invoicingText } from '../../../../i18n/invoicing';
import ErpLayout from '../../../../layouts/ErpLayout';
import { useAnchor } from '../../../../lib/useAnchor';

interface Props {
    firm: { name: string };
    fiscal: IssAnswers & FiscalSettings & { regime: string | null };
    /** Each part is there only for who may change it. */
    can_manage_finance: boolean;
    can_manage_profile: boolean;
    can_see_report: boolean;
    is_admin: boolean;
    profile: TaxProfile | null;
    iss: { settings: IssSettings; rate_options: number[] } | null;
    nfse: {
        settings: FirmNfseSettings;
        route: ProviderRoute;
        cert_custody_enabled: boolean;
        certificates: FirmCertificateSummary[];
        rules_start: string;
        production_notice: string | null;
    } | null;
}

/** A part of the page that links lead to: `#regime`, `#iss`, `#perfil` and `#nfse`. */
function Part({ id, children }: { id: string; children: ReactNode }) {
    return (
        <div id={id} tabIndex={-1} className="scroll-mt-24 outline-none">
            {children}
        </div>
    );
}

/** What the person may not change, and who may. */
function Locked({ title, lines }: { title: string; lines: string[] }) {
    return (
        <SectionCard title={title} className="text-sm">
            {lines.map((line) => (
                <p key={line} className="text-foreground-muted">
                    {line}
                </p>
            ))}
        </SectionCard>
    );
}

function Regime({ fiscal, can_manage_finance: canManage }: Props) {
    const { legal_form, tax_regime, revenue_recognition } = fiscal;
    if (canManage) return <RegimeForm fiscal={{ legal_form, tax_regime, revenue_recognition }} />;
    const regime = fiscal.regime ? t.regime[fiscal.regime] : t.notApplicable;
    const answer = [regime, t.basis[revenue_recognition] ?? revenue_recognition].join(' · ');
    return <Locked title={financeText.fiscal} lines={[answer, t.profile.locked.finance]} />;
}

function Iss({ iss, is_admin: isAdmin }: Props) {
    if (!iss) return <Locked title={invoicingText.issSettings} lines={[t.profile.locked.finance]} />;
    return <IssSettingsForm settings={iss.settings} rateOptions={iss.rate_options} isAdmin={isAdmin} />;
}

function Profile({ profile, fiscal, can_manage_profile: canManage }: Props) {
    if (fiscal.regime === null) return <Locked title={t.profile.title} lines={[t.notApplicable]} />;
    if (!canManage || !profile) return <Locked title={t.profile.title} lines={[t.profile.locked.profile]} />;
    return (
        <section aria-labelledby="profile-title" className="space-y-3">
            <h2 id="profile-title" className="font-serif text-xl text-foreground">
                {t.profile.title}
            </h2>
            <p className="text-sm font-semibold text-foreground">{t.disclaimer}</p>
            {/* A saved profile has a new revision, which the next save must carry. */}
            <TaxConfigForm key={profile.revision} profile={profile} iss={fiscal} action={TAX_SETTINGS} />
        </section>
    );
}

function Nfse({ nfse }: Props) {
    if (!nfse) return <Locked title={invoicingText.nfse.sectionTitle} lines={[t.profile.locked.nfse]} />;
    return (
        <NfseSettingsCard
            settings={nfse.settings}
            route={nfse.route}
            certCustodyEnabled={nfse.cert_custody_enabled}
            certificates={nfse.certificates}
            rulesStart={nfse.rules_start}
            productionNotice={nfse.production_notice}
        />
    );
}

const PARTS = [
    ['regime', Regime],
    ['iss', Iss],
    ['perfil', Profile],
    ['nfse', Nfse],
] as const;

export default function ImpostosConfig(props: Props) {
    useAnchor();
    const back = props.can_see_report && (
        <Link className={textLink} href={TAX_PAGE}>
            {t.back}
        </Link>
    );
    return (
        <ErpLayout firmName={props.firm.name} title={t.configTitle} lead={back} description={t.configDescription}>
            <Head title={`${t.configTitle} — ActaZ`} />
            <div className="space-y-6">
                <PageFlash className="" />
                {PARTS.map(([id, Content]) => (
                    <Part key={id} id={id}>
                        <Content {...props} />
                    </Part>
                ))}
            </div>
        </ErpLayout>
    );
}
