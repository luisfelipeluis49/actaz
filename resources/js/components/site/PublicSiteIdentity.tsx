import { siteIdentityText } from '../../i18n/siteIdentity';

export interface PublicIdentity {
    name: string;
    registrations: string[];
}

export default function PublicSiteIdentity({ identity }: { identity: PublicIdentity }) {
    return (
        <p className="text-sm [overflow-wrap:anywhere]">
            <span className="block font-semibold">
                {siteIdentityText.responsible}: {identity.name}
            </span>
            {identity.registrations.join(' · ')}
        </p>
    );
}
