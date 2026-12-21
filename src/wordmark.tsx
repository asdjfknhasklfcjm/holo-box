const roundO = "M0 41A26 26 0 1 1 52 41A26 26 0 1 1 0 41ZM16 41A10 11 0 1 1 36 41A10 11 0 1 1 16 41Z";

// 星光圆体 · A. Keep the star transparent on both sidebar backgrounds.
export function Wordmark() {
  return (
    <svg className="wordmark" viewBox="0 -3 360 74" role="img" aria-label="Holo Box"
      fill="currentColor" fillRule="evenodd" strokeLinecap="round" strokeLinejoin="round">
      <g transform="translate(1 0)">
        <path fill="none" stroke="currentColor" strokeWidth="18" d="M9 10V57M46 10V57M9 33H46" />
        <path transform="translate(59 0)" d={roundO} />
        <path fill="none" stroke="currentColor" strokeWidth="17" d="M124 9V57" />
        <path transform="translate(137 0)" d={roundO} />
      </g>
      <g transform="translate(1 0)" fill="var(--accent)">
        <path transform="translate(200 0)" d="M10 2H32C56 2 60 24 48 32C64 39 58 66 35 66H10Q0 66 0 56V12Q0 2 10 2ZM18 16V27H30C39 27 39 16 30 16ZM18 39V52H32C42 52 42 39 32 39Z" />
        <path transform="translate(260 0)" d="M0 41A26 26 0 1 1 52 41A26 26 0 1 1 0 41ZM26 25C28 25 28 34 33 37Q36 39 41 40Q44 41 41 42Q30 44 28 54Q26 61 24 54Q22 44 11 42Q8 41 11 40Q22 38 24 28Q25 25 26 25Z" />
        <path fill="none" stroke="var(--accent)" strokeWidth="16" d="M321 24L350 58M350 24L321 58" />
      </g>
    </svg>
  );
}
