/** 20 px line icons of the finance and hours screens. */
function LineIcon({ d }: { d: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-5"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d={d} />
        </svg>
    );
}

export const ReceiptIcon = () => <LineIcon d="M6 3.5h12v17l-3-2-3 2-3-2-3 2v-17ZM9.5 8h5M9.5 12h5" />;
export const LedgerIcon = () => (
    <LineIcon d="M4 7h13a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V7Zm0 0a3 3 0 0 1 3-3h9v3M16 13.5h.01" />
);
export const BankIcon = () => <LineIcon d="M4 9.5 12 4l8 5.5M5.5 10v7M10 10v7M14 10v7M18.5 10v7M4 20h16" />;
export const ClockIcon = () => <LineIcon d="M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18Zm0-13.5V12l3 2" />;
export const CheckIcon = () => <LineIcon d="m8.5 12.2 2.4 2.4 4.8-5M12 21a9 9 0 1 1 0-18 9 9 0 0 1 0 18Z" />;
export const PersonIcon = () => (
    <LineIcon d="M12 12a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7Zm-6.5 7.5a6.5 6.5 0 0 1 13 0" />
);
