import init from '/pkg/send_web.js';
init().catch(error => {
  document.getElementById('status').textContent = String(error);
});
