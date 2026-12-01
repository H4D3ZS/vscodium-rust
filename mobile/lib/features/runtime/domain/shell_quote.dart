/// Quotes [value] as one POSIX shell word.
String shellQuote(String value) => "'${value.replaceAll("'", r"'\''")}'";
