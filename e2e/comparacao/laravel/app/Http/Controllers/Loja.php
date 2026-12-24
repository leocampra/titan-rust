<?php

namespace App\Http\Controllers;

use App\Models\Pedido;
use App\Models\Produto;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;

class Loja extends Controller
{
    private function daCategoria(string $c, int $quantos)
    {
        return Produto::where('categoria', $c)->orderBy('id')->limit($quantos)->get();
    }

    public function lista(Request $request)
    {
        $c = (string) $request->query('c');

        return ['itens' => $this->daCategoria($c, 20), 'total' => Produto::where('categoria', $c)->count()];
    }

    public function pede(Request $request)
    {
        $novo = $request->validate([
            'cliente' => 'required|string|min:1|max:60',
            'produto_id' => 'required|integer',
            'quantidade' => 'required|integer|min:1|max:100',
        ]);
        $feito = DB::transaction(function () use ($novo) {
            $produto = Produto::findOrFail($novo['produto_id']);

            return Pedido::create([...$novo, 'total' => bcmul($produto->preco, (string) $novo['quantidade'], 2)]);
        });

        return response()->json(['id' => $feito->id, 'total' => $feito->total]);
    }

    public function vitrine(Request $request)
    {
        $c = (string) $request->query('c');

        return view('vitrine', ['categoria' => $c, 'produtos' => $this->daCategoria($c, 50)]);
    }
}
