// Shared DOM helpers, exported as an ES module.
export const qs = (selector, root = document) => root.querySelector(selector);
export const qsa = (selector, root = document) => Array.from(root.querySelectorAll(selector));

export function announce(message, statusId = 'status') {
  const status = qs(`#${statusId}`);
  if (status) {
    status.textContent = message;
  }
}

export function describeInvalid(input, message) {
  input.setAttribute('aria-invalid', 'true');
  announce(message);
}

export function clearInvalid(input) {
  input.removeAttribute('aria-invalid');
}
