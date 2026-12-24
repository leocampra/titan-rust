@extends('moldura')
@section('conteudo')
  <h1>{{ $categoria }}</h1>
  <table>
    @foreach ($produtos as $p)<tr><td><a href="/produtos/{{ $p->id }}">{{ $p->nome }}</a></td><td>R$ {{ $p->preco }}</td><td>@if ($p->estoque == 0) esgotado @else {{ $p->estoque }} em estoque @endif</td></tr>
    @endforeach
  </table>
@endsection
