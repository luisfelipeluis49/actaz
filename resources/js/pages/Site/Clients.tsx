import SiteLayout, { SiteHeader } from '../../layouts/SiteLayout';

export default function Clients() {
    return (
        <SiteLayout title="Clientes" description="Área de clientes da Gammaro & Gonçalves.">
            <div className="rounded-b-[1rem] bg-navy pb-8">
                <SiteHeader current="clientes" />
            </div>
        </SiteLayout>
    );
}
