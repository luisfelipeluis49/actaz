import { Section } from '@/components/ui';

import { formatIsoDateBR } from '../../i18n/cases';
import CaseCredentials from './cases/CaseCredentials';
import { Members, StrictSeal } from './cases/SealedAccess';
import SecrecyLifting from './cases/SecrecyLifting';

export { RELEASE_QUESTION } from './cases/SecrecyLifting';

/** Props built by `law::confidentiality::for_case` (#28, #99). */
export interface Confidentiality {
    is_sealed: boolean;
    strict_seal: boolean;
    can_manage_strict: boolean;
    strict_needs_membership: boolean;
    views: { user_name: string | null; surface: string; viewed_at: string }[];
    can_manage_members: boolean;
    members: { user_id: number; name: string; added_at: string }[];
    candidates: { id: number; name: string }[];
    can_view_credentials: boolean;
    can_manage_credentials: boolean;
    credentials: { id: number; portal_name: string; court_ref: string | null }[];
    /** Lifting the secrecy (#105): the decision's date, once recorded. */
    secrecy_lifted_on: string | null;
    can_lift_secrecy: boolean;
    can_handle_erasure: boolean;
    /** Last day of the 5-year retention period, once the case was finally archived. */
    retention_until: string | null;
}

/** Who sees the case, or that everyone does again. */
function rule({ is_sealed, strict_seal, secrecy_lifted_on }: Confidentiality): string | null {
    if (is_sealed) {
        return strict_seal
            ? 'Sigilo estrito: só os membros abaixo e os administradores do escritório veem este processo (art. 189, § 1º, do CPC). Os acessos ficam registrados.'
            : 'Só os membros abaixo, os sócios (perfil com gestão de sigilo) e os administradores veem este processo (art. 189, § 1º, do CPC).';
    }
    if (!secrecy_lifted_on) return null;
    return `Segredo de justiça levantado por decisão de ${formatIsoDateBR(secrecy_lifted_on)}; processo liberado para o escritório.`;
}

function SealedBlocks({ caseId, c }: { caseId: number; c: Confidentiality }) {
    return (
        <>
            <Members caseId={caseId} confidentiality={c} />
            {(c.can_manage_strict || c.strict_needs_membership) && (
                <StrictSeal caseId={caseId} strictSeal={c.strict_seal} canManage={c.can_manage_strict} />
            )}
            {c.can_lift_secrecy && <SecrecyLifting caseId={caseId} liftedOn={c.secrecy_lifted_on} />}
        </>
    );
}

/**
 * The sealed case's allow-list (Art. 189 §1 CPC), strict secrecy, the lifting of the secrecy and the case's court
 * credentials. The view log (#99) stands on its own, in `AccessLog`.
 */
export default function CaseConfidentialityPanel({
    caseId,
    confidentiality: c,
}: {
    caseId: number;
    confidentiality: Confidentiality;
}) {
    if (!c.is_sealed && !c.can_view_credentials && !c.secrecy_lifted_on) return null;
    return (
        <Section id="case-confidentiality" title="Sigilo e credenciais" description={rule(c)}>
            <div className="divide-y divide-border">
                {c.is_sealed && <SealedBlocks caseId={caseId} c={c} />}
                {c.can_view_credentials && <CaseCredentials credentials={c.credentials} />}
            </div>
        </Section>
    );
}
