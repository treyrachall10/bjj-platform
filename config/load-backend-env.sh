# Local backend environment loader. Source this file; do not execute it.
#
#   . ./config/load-backend-env.sh
#   bjj_load_backend_env dev-local
#
# The selected environment chooses config/<environment>.env. A variable that is
# already set in the process is left unchanged. The file is refused when its
# BJJ_ENV disagrees with the selected environment or with an already-exported
# BJJ_ENV. The backend binary never sees the file name; it only reads the
# variables this procedure exports.

bjj_load_env_file() {
  local selected="$1"
  local file="$2"
  local require_label="$3"
  local line key value

  if [ ! -f "$file" ]; then
    echo "cannot load ${file}: file is missing" >&2
    return 1
  fi

  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    case "$line" in
      '' | \#*) continue ;;
    esac
    case "$line" in
      *=*) ;;
      *)
        echo "cannot load ${file}: expected KEY=VALUE" >&2
        return 1
        ;;
    esac
    key="${line%%=*}"
    value="${line#*=}"
    key="${key%"${key##*[![:space:]]}"}"
    key="${key#"${key%%[![:space:]]*}"}"
    if [ "$key" = "BJJ_ENV" ]; then
      if [ "$value" != "$selected" ]; then
        echo "cannot load ${file}: BJJ_ENV disagrees with selected environment ${selected}" >&2
        return 1
      fi
      if [ -n "${BJJ_ENV+x}" ] && [ -n "$BJJ_ENV" ] && [ "$BJJ_ENV" != "$value" ]; then
        echo "cannot load ${file}: BJJ_ENV disagrees with the process environment" >&2
        return 1
      fi
    fi
    if [ -z "${!key+x}" ]; then
      export "${key}=${value}"
    fi
  done <"$file"

  if [ "$require_label" = "required" ]; then
    local file_env
    file_env="$(grep -E '^[[:space:]]*BJJ_ENV=' "$file" | tail -n 1 | sed 's/^[[:space:]]*BJJ_ENV=//')"
    if [ -z "$file_env" ]; then
      echo "cannot load ${file}: BJJ_ENV is required" >&2
      return 1
    fi
    if [ "$file_env" != "$selected" ]; then
      echo "cannot load ${file}: BJJ_ENV disagrees with selected environment ${selected}" >&2
      return 1
    fi
  fi
}

bjj_load_backend_env() {
  local selected="$1"
  local root
  case "$selected" in
    dev-local | dev-cloud | production) ;;
    *)
      echo "unknown environment: ${selected}" >&2
      return 1
      ;;
  esac

  root="$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
  bjj_load_env_file "$selected" "${root}/config/${selected}.env" required || return 1

  if [ -f "${root}/config/${selected}.secrets.env" ]; then
    bjj_load_env_file "$selected" "${root}/config/${selected}.secrets.env" optional || return 1
  fi
}
