/** The logo: FEIYE set in Tomorrow SemiBold. Drawn as outlines, so its edges are exactly the letters' edges. */
export function Wordmark({ className, start }: { className?: string; start?: boolean }) {
  return (
    <svg viewBox="0 0 2877 737" preserveAspectRatio={start ? "xMinYMid" : undefined} role="img" aria-label="Feiye" className={className} fill="currentColor">
      <path d="M0 737V0H523V133H156V307H478V435H156V737ZM611 737V0H1143V133H767V291H1108V419H767V604H1143V737ZM1243 737V609H1321V128H1243V0H1551V128H1473L1471 609H1551V737ZM1858 737V473L1821 441L1606 0H1785L1921 331H1951L2086 0H2265L2050 441L2013 473V737ZM2345 737V0H2877V133H2501V291H2842V419H2501V604H2877V737Z" />
    </svg>
  )
}
