#!/usr/bin/env bash
# Optional scan step for the GitHub Action (see action.yml). Arguments come
# from the newline-separated `args` input, one argument per line, and are
# never evaluated by a shell. The gate's exit code is recorded, not raised, so
# the SARIF upload can still run; action.yml re-raises it afterwards.
set -euo pipefail

fail() {
  echo "::error title=ts-crap scan::$*" >&2
  # Invalid input still publishes the documented exit-code output.
  if [[ -n "${GITHUB_OUTPUT:-}" ]]; then echo "exit-code=2" >> "$GITHUB_OUTPUT"; fi
  exit 2
}

executable=${TS_CRAP_ACTION_EXECUTABLE:?executable is not set}
if [[ "${RUNNER_OS:-}" == Windows ]]; then executable=$(cygpath -u "$executable"); fi
sarif=${TS_CRAP_ACTION_SARIF:-false}
[[ "$sarif" == true || "$sarif" == false ]] || fail "sarif must be true or false"
job_summary=${TS_CRAP_ACTION_JOB_SUMMARY:-false}
[[ "$job_summary" == true || "$job_summary" == false ]] || fail "job-summary must be true or false"

args=()
while IFS= read -r line || [[ -n "$line" ]]; do
  line=${line%$'\r'}
  if [[ -n "${line//[[:space:]]/}" ]]; then args+=("$line"); fi
done <<< "${TS_CRAP_ACTION_ARGS:-}"

# With SARIF, one scan produces the report, so the uploaded report and the
# gate result always come from the same inputs. Options before `--` that would
# change or conflict with the SARIF report are rejected. The scan root is
# tracked so report paths can be made relative to the checkout.
scan_root=.
if [[ "$sarif" == true ]]; then
  previous=
  for arg in ${args[@]+"${args[@]}"}; do
    if [[ "$previous" == --root ]]; then scan_root=$arg; fi
    previous=$arg
    case "$arg" in
      --) break ;;
      --root=*) scan_root=${arg#--root=} ;;
      --format|--format=*|--output|--output=*|-o|-o*)
        fail "do not pass $arg in args when sarif is true; the action writes the SARIF report" ;;
      --only-failing|--only-failing=*|--sort|--sort=*|--top|--top=*)
        fail "$arg is not supported when sarif is true" ;;
    esac
  done
  report=$(mktemp -d "${RUNNER_TEMP:?RUNNER_TEMP is not set}/ts-crap-sarif.XXXXXX")/ts-crap.sarif
fi

# The job summary comes from a JSON report written by the same scan with
# --report, which ts-crap 4.1.0 added; older releases scan without a summary.
summary_args=()
summary_report=
installed=${TS_CRAP_ACTION_INSTALLED_VERSION:-}
if [[ "$job_summary" == true && -n "${GITHUB_STEP_SUMMARY:-}" \
      && "$installed" =~ ^([0-9]+)\.([0-9]+)\. ]] \
   && (( BASH_REMATCH[1] > 4 || (BASH_REMATCH[1] == 4 && BASH_REMATCH[2] >= 1) )); then
  # The summary is optional: a temporary directory that cannot be created
  # skips it with a warning instead of failing the scan.
  if summary_dir=$(mktemp -d "${RUNNER_TEMP:?RUNNER_TEMP is not set}/ts-crap-summary.XXXXXX"); then
    summary_report=$summary_dir/ts-crap.json
    summary_args=(--report "json=$summary_report")
  else
    echo "::warning title=ts-crap scan::could not create a temporary directory; no job summary will be written"
  fi
fi

# Scan output contains PR-controlled text (paths, function names). Suspend
# workflow commands while it prints so it cannot forge annotations or outputs.
token=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
echo "::stop-commands::$token"
# New scanners opt in through this variable. Older releases already enforce the gate.
export TS_CRAP_FAIL_ON_VIOLATION=1
warning=
set +e
if [[ "$sarif" == false ]]; then
  "$executable" ${summary_args[@]+"${summary_args[@]}"} ${args[@]+"${args[@]}"}
  status=$?
else
  "$executable" --format sarif --output "$report" \
    ${summary_args[@]+"${summary_args[@]}"} ${args[@]+"${args[@]}"}
  status=$?
  if [[ ! -f "$report" ]]; then
    :
  elif command -v python3 >/dev/null 2>&1; then
    helper="$(dirname "${BASH_SOURCE[0]}")/sarif.py"
    native_report=$report
    if [[ "${RUNNER_OS:-}" == Windows ]]; then
      helper=$(cygpath -w "$helper")
      native_report=$(cygpath -w "$report")
    fi
    # UTF-8 mode: non-ASCII names must print on non-UTF-8 Windows code pages.
    python3 -I -X utf8 "$helper" "$native_report" "$scan_root" "${GITHUB_WORKSPACE:-$PWD}"
    case $? in
      0) ;;
      3) warning="scan root $scan_root is outside the checkout; SARIF paths stay relative to it" ;;
      *) warning="could not post-process the SARIF report; its paths stay relative to the scan root" ;;
    esac
  else
    warning="python3 is not available; SARIF paths stay relative to the scan root"
  fi
fi
set -e
echo "::$token::"
if [[ -n "$warning" ]]; then echo "::warning title=ts-crap scan::$warning"; fi

# 0 = pass, 1 = gate failure, anything else = invalid setup or input.
if (( status > 1 )); then status=2; fi
echo "exit-code=$status" >> "$GITHUB_OUTPUT"
if [[ -n "$summary_report" ]]; then
  if command -v python3 >/dev/null 2>&1; then
    helper="$(dirname "${BASH_SOURCE[0]}")/summary.py"
    native_summary=$summary_report
    if [[ "${RUNNER_OS:-}" == Windows ]]; then
      helper=$(cygpath -w "$helper")
      native_summary=$(cygpath -w "$summary_report")
    fi
    python3 -I -X utf8 "$helper" "$native_summary" "$status" "$GITHUB_STEP_SUMMARY" \
      || echo "::warning title=ts-crap scan::could not write the job summary"
  else
    echo "::warning title=ts-crap scan::python3 is not available; no job summary was written"
  fi
fi
if [[ "$sarif" == true && -f "$report" ]]; then
  if [[ "${RUNNER_OS:-}" == Windows ]]; then report=$(cygpath -w "$report"); fi
  echo "sarif-file=$report" >> "$GITHUB_OUTPUT"
fi
