import type { FontPairPreset, PalettePreset, SiteTheme } from '../../site/siteTheme';

/** Props of Erp/Adm/SiteIdentity. */
export interface SiteIdentityProps {
    firm_id: number;
    firm_name: string;
    identity: {
        revision: number;
        responsible_name: string | null;
        registrations: { state: string; number: string }[];
        revocation_email: string | null;
        revocation_phone: string | null;
        website_assistant_enabled: boolean;
        transfer_basis_confirmed_on: string | null;
        transfer_mechanism: string | null;
        transfer_destination_countries: string | null;
        transfer_settings_revision: number;
        erp_ai_enabled: boolean;
        erp_ai_confirmed_on: string | null;
        erp_ai_auto_run_read_only: boolean;
        erp_ai_auto_run_confirmed_on: string | null;
        microsoft_connector_enabled: boolean;
        microsoft_connector_confirmed_on: string | null;
        microsoft_connector_revision: number;
        ai_max_tier: 'fast' | 'balanced' | 'reasoning';
        ai_monthly_token_budget: number | null;
        ai_classifier_enabled: boolean;
        ai_limits_confirmed_on: string | null;
        ai_monthly_tokens_used: number;
    };
    website?: Website;
    theme: SiteTheme;
    theme_presets: PalettePreset[];
    font_pair_presets: FontPairPreset[];
}

/** The public website: its switch and its content (ADR 0091). */
export interface Website {
    enabled: boolean;
    /** False until the content is saved: the values are then a suggestion, and nobody sees them on the website. */
    saved: boolean;
    revision: number;
    phone: string | null;
    email: string | null;
    address: string | null;
    office_hours: string | null;
    practice_areas: string[];
    lawyers: { state: string; number: string; name: string }[];
    area_options: { slug: string; title: string }[];
}

export type Identity = SiteIdentityProps['identity'];
