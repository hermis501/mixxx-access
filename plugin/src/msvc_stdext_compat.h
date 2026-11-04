#pragma once

// Qt 6.5.x headers use stdext::make_(un)checked_array_iterator for MSVC, which
// the VS 2026 STL removed (fixed in later Qt releases). We must build against
// Qt 6.5 to match Mixxx 2.5, so provide pass-through replacements. Qt itself
// falls back to the plain pointer on other compilers, so this is equivalent.
#if defined(_MSC_VER)
#include <cstddef>

namespace stdext {

template <typename Iterator>
constexpr Iterator make_checked_array_iterator(Iterator it, std::size_t) {
    return it;
}

template <typename Iterator>
constexpr Iterator make_unchecked_array_iterator(Iterator it) {
    return it;
}

} // namespace stdext
#endif
