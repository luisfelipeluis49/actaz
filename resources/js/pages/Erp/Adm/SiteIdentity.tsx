import { Head, usePage } from '@inertiajs/react';

import { AiLimitsForm } from '../../../components/adm/site-identity/AiLimitsForm';
import { IdentityForm } from '../../../components/adm/site-identity/IdentityForm';
import { SiteThemeSection } from '../../../components/adm/site-identity/ThemeSection';
import {
    ErpAiAutoRunToggle,
    ErpAiToggle,
    MicrosoftConnectorToggle,
    WebsiteAssistantToggle,
} from '../../../components/adm/site-identity/ToggleForms';
import type { SiteIdentityProps } from '../../../components/adm/site-identity/types';
import { siteIdentityText as text } from '../../../i18n/siteIdentity';
import ErpLayout from '../../../layouts/ErpLayout';

function Publication() {
    const { siteIdentity } = usePage<{ siteIdentity: { missing: string[] } }>().props;
    return (
        <>
            <p>{text.publicationHelp}</p>
            {siteIdentity.missing.length === 0 && <p>{text.publicationReady}</p>}
        </>
    );
}

function Saved() {
    const { status } = usePage<{ status?: string | null }>().props;
    return <div role="status">{status && <p className="text-sm font-medium text-success">{status}</p>}</div>;
}

/** /adm/site-identity: public-site identity, AI and connector settings, and the website theme. */
export default function SiteIdentity({
    firm_id,
    firm_name,
    identity,
    theme,
    theme_presets,
    font_pair_presets,
}: SiteIdentityProps) {
    const base = `/adm/site-identity/${firm_id}`;
    return (
        <ErpLayout firmName={firm_name} title={text.settings} description={<Publication />}>
            <Head title={text.settings} />
            <div className="space-y-6">
                <Saved />
                <IdentityForm firmId={firm_id} identity={identity} />
                <WebsiteAssistantToggle base={base} identity={identity} />
                <ErpAiToggle base={base} identity={identity} />
                <ErpAiAutoRunToggle base={base} identity={identity} />
                <AiLimitsForm base={base} identity={identity} />
                <MicrosoftConnectorToggle base={base} identity={identity} />
                <SiteThemeSection
                    firmId={firm_id}
                    firmName={firm_name}
                    theme={theme}
                    palettePresets={theme_presets}
                    fontPairPresets={font_pair_presets}
                />
            </div>
        </ErpLayout>
    );
}
