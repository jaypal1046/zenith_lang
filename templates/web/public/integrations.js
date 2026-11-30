window.addEventListener('zenith:platform', ({ detail: { name, payload } }) => {
    // Initialize browser SDKs on 'app:startup' and handle game events here.
});

window.addEventListener('pagehide', () => {
    // Release browser SDK resources here when the page is leaving.
});
