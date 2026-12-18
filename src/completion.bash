# Bash completion for `cargo asan`: completes `cargo asan <args>` exactly like
# `cargo <args>`, by wrapping cargo's own completion function.
#
# Install: echo 'eval "$(cargo asan --completions bash)"' >> ~/.bashrc

# Load cargo's completion now (bash-completion loads it lazily otherwise).
__load_completion cargo 2>/dev/null || _completion_loader cargo 2>/dev/null

__cargo_asan_spec=$(complete -p cargo 2>/dev/null)
__cargo_asan_inner=$(sed -n 's/.* -F \([^ ]*\) .*/\1/p' <<<"$__cargo_asan_spec")

if [[ -n $__cargo_asan_inner && $__cargo_asan_inner != _cargo_asan ]]; then
    _cargo_asan() {
        # Find `asan` as the subcommand: the first word not starting with
        # `-` or `+`, before the word being completed.
        local i found=0
        for ((i = 1; i < COMP_CWORD; i++)); do
            case ${COMP_WORDS[i]} in
                asan) break ;;
                [-+]*) ;;
                *) i=$COMP_CWORD; break ;;
            esac
        done

        if ((i < COMP_CWORD)); then
            # Locate word i in COMP_LINE by walking over the words before it.
            local rest=$COMP_LINE trimmed off j
            for ((j = 0; j <= i; j++)); do
                trimmed=${rest#"${rest%%[![:space:]]*}"}
                [[ $trimmed == "${COMP_WORDS[j]}"* ]] || break
                off=$((${#COMP_LINE} - ${#trimmed}))
                rest=${trimmed#"${COMP_WORDS[j]}"}
            done
            if ((j > i)); then
                COMP_LINE=${COMP_LINE:0:off}${COMP_LINE:off+4}
                ((COMP_POINT -= 4))
                COMP_WORDS=("${COMP_WORDS[@]:0:i}" "${COMP_WORDS[@]:i+1}")
                ((COMP_CWORD--))
                found=1
            fi
        fi

        "$__cargo_asan_inner" cargo "${COMP_WORDS[COMP_CWORD]}" "${COMP_WORDS[COMP_CWORD - 1]}"

        # Our own options, right after `asan`.
        local cur=${COMP_WORDS[COMP_CWORD]}
        if ((found)) && [[ $cur == -* ]]; then
            for ((j = i; j < COMP_CWORD; j++)); do
                [[ ${COMP_WORDS[j]} == [-+]* ]] || return 0
            done
            COMPREPLY+=($(compgen -W '--dry-run --completions' -- "$cur"))
        fi
    }
    # Same options as cargo's registration, with our function.
    eval "${__cargo_asan_spec/ -F $__cargo_asan_inner / -F _cargo_asan }"
fi
unset __cargo_asan_spec
