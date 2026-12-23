import { useForm } from '@inertiajs/react';

import type { FirmNfseSettings } from './invoicing-types';

const SAO_PAULO_IBGE = '3550308';
const percent = (bps: number | null) => (bps === null ? '' : (bps / 100).toFixed(2));

export function useNfseSettingsForm(settings: FirmNfseSettings) {
    return useForm({
        enabled: settings.enabled,
        environment: settings.environment,
        // M4: production confirmation checkbox NEVER arrives pre-ticked.
        confirm_production: false,
        cnpj: settings.cnpj ?? '',
        municipal_registration: settings.municipal_registration ?? '',
        municipality_ibge: settings.municipality_ibge ?? '',
        municipality_convenio: settings.municipality_convenio,
        formerly_simples_migrated: settings.formerly_simples_migrated,
        op_simp_nac: settings.op_simp_nac ?? '',
        reg_ap_trib_sn: settings.reg_ap_trib_sn ?? '',
        reg_esp_trib: settings.reg_esp_trib,
        national_service_code: settings.national_service_code ?? '',
        municipal_service_code: settings.municipal_service_code ?? '',
        nbs_code: settings.nbs_code ?? '',
        ibscbs_c_ind_op: settings.ibscbs_c_ind_op ?? '',
        ibscbs_cst: settings.ibscbs_cst ?? '',
        ibscbs_c_class_trib: settings.ibscbs_c_class_trib ?? '',
        iss_rate_percent: percent(settings.iss_rate_bps),
        rps_taxation: settings.rps_taxation ?? '',
        own_pis_rate_percent: percent(settings.own_pis_rate_bps),
        own_cofins_rate_percent: percent(settings.own_cofins_rate_bps),
        reg_ap_ibscbs_sn: settings.reg_ap_ibscbs_sn ?? '',
        // The five requirements are confirmed again for each new choice, never pre-ticked.
        confirm_ibscbs_reduction: false,
        approx_federal_percent: percent(settings.approx_federal_bps),
        approx_state_percent: percent(settings.approx_state_bps),
        approx_city_percent: percent(settings.approx_city_bps),
        approx_source: settings.approx_source ?? '',
        approx_source_date: settings.approx_source_date ?? '',
        dps_series: settings.dps_series ?? '',
        next_dps_number: settings.next_dps_number,
    });
}

export type SettingsForm = ReturnType<typeof useNfseSettingsForm>;

/** The firm issues through the city itself: outside Simples in São Paulo, unless it left Simples recently. */
export function issuesThroughSaoPaulo(data: SettingsForm['data']) {
    return data.op_simp_nac === '1' && data.municipality_ibge === SAO_PAULO_IBGE && !data.formerly_simples_migrated;
}

/** The national note states CBS and IBS apart, so ActaZ needs the city's ISS rate to split the fee. */
export function splitsTheFee(data: SettingsForm['data']) {
    return data.op_simp_nac === '1' && data.reg_esp_trib === '0' && !issuesThroughSaoPaulo(data);
}
