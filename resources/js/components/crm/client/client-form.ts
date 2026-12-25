import type { InertiaFormProps } from '@inertiajs/react';

export type ClientKind = 'person' | 'company';

export interface StoredClient {
    id: number;
    /** The version of the contact this page was opened with. */
    revision: string;
    contact_type: string;
    kind: ClientKind;
    name: string;
    email: string | null;
    phone: string | null;
    contact_person: string | null;
    document: string | null;
    /** An old number that a person must look at, masked. */
    document_to_review: string | null;
    address: {
        street: string;
        number: string;
        complement: string;
        district: string;
        city_ibge: string;
        postal_code: string;
    } | null;
    city: string | null;
}

export function clientValues(client: StoredClient | null) {
    const address = client?.address;
    return {
        kind: client?.kind ?? ('person' as ClientKind),
        name: client?.name ?? '',
        document: client?.document ?? '',
        contact_person: client?.contact_person ?? '',
        email: client?.email ?? '',
        phone: client?.phone ?? '',
        address_postal_code: address?.postal_code ?? '',
        address_street: address?.street ?? '',
        address_number: address?.number ?? '',
        address_complement: address?.complement ?? '',
        address_district: address?.district ?? '',
        address_city_ibge: address?.city_ibge ?? '',
        confirm_same_document: false,
        revision: client?.revision ?? '',
    };
}

export type ClientForm = InertiaFormProps<ReturnType<typeof clientValues>>;
